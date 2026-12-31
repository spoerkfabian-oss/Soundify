//! Sound output through the system's default device.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use assert_no_alloc::assert_no_alloc;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, SupportedBufferSize};

/// Longest stretch rendered at once.
const MAX_FRAMES: usize = 1024;

/// Fills the left and right buffer with the next samples. Runs on the audio thread: the
/// real-time rules in `CLAUDE.md` apply.
pub trait Render: Send + 'static {
    /// Overwrites both buffers, which are equally long.
    fn render(&mut self, left: &mut [f32], right: &mut [f32]);
}

/// Why there is no sound.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    /// No output device at all.
    #[error("no sound output found; connect speakers or headphones")]
    NoDevice,
    /// The device wants samples in a format nobody uses for output.
    #[error("the sound output uses an unsupported sample format ({0})")]
    Format(SampleFormat),
    /// The system refused.
    #[error("the sound output could not be opened: {0}")]
    System(#[from] cpal::Error),
}

/// What the user wants. What the device cannot do is replaced by its own settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputWish {
    /// None for the one that the system uses.
    pub device: Option<OutputDevice>,
    /// Samples per second.
    pub sample_rate: Option<u32>,
    /// Samples per block: few answer quickly, many stutter less.
    pub block: Option<u32>,
}

/// A device that can play sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDevice {
    /// Finds it quickly. Linux may give it to another device after a restart.
    pub id: String,
    /// Name for people.
    pub name: String,
}

/// All devices that can play sound. Can take a while.
pub fn output_devices() -> Vec<OutputDevice> {
    let devices = cpal::default_host().output_devices();
    let devices = devices.into_iter().flatten().filter_map(|d| {
        Some(OutputDevice {
            id: d.id().ok()?.to_string(),
            name: d.description().ok()?.name().to_owned(),
        })
    });
    // Linux offers one that throws everything away.
    let devices = devices.filter(|d| d.id != "alsa:null");
    let mut all: Vec<OutputDevice> = devices.collect();
    // Two of the same name could not be told apart.
    let names: Vec<String> = all.iter().map(|d| d.name.clone()).collect();
    for device in &mut all {
        if names.iter().filter(|n| **n == device.name).count() > 1 {
            let place = device.id.split_once(':').map_or(&*device.id, |(_, p)| p);
            device.name = format!("{} ({place})", device.name);
        }
    }
    all
}

/// The device with this name: the one with the same id, or any other.
fn find(host: &cpal::Host, wanted: &OutputDevice) -> Option<cpal::Device> {
    let same = |d: &cpal::Device| {
        d.description()
            .is_ok_and(|d| is_named(&wanted.name, d.name()))
    };
    let quick = wanted.id.parse().ok().and_then(|id| host.device_by_id(&id));
    quick
        .filter(same)
        .or_else(|| host.output_devices().ok()?.find(same))
}

/// Whether `shown` is `name`, perhaps with a place as in [`output_devices`].
fn is_named(shown: &str, name: &str) -> bool {
    let rest = shown.strip_prefix(name);
    rest.is_some_and(|r| r.is_empty() || r.starts_with(" (") && r.ends_with(')'))
}

/// The settings of `device` that come closest to the wish.
fn choose(
    device: &cpal::Device,
    wish: &OutputWish,
) -> Result<(cpal::StreamConfig, SampleFormat), cpal::Error> {
    let mut supported = device.default_output_config()?;
    if let Some(rate) = wish.sample_rate.filter(|r| *r != supported.sample_rate()) {
        let same = |c: &cpal::SupportedStreamConfigRange| {
            c.channels() == supported.channels() && c.sample_format() == supported.sample_format()
        };
        let ranges = device.supported_output_configs();
        let mut ranges = ranges.into_iter().flatten().filter(same);
        if let Some(found) = ranges.find_map(|c| c.try_with_sample_rate(rate)) {
            supported = found;
        }
    }
    let mut config = supported.config();
    if let Some(block) = wish.block {
        let block = match *supported.buffer_size() {
            // Windows tells only the size of its own steps, and takes any larger store.
            SupportedBufferSize::Range { min, max } if min < max => block.clamp(min, max),
            _ => block,
        };
        config.buffer_size = BufferSize::Fixed(block);
    }
    Ok((config, supported.sample_format()))
}

/// A running output. Dropping it stops the sound.
pub struct AudioOutput {
    /// Playing as long as it exists.
    _stream: cpal::Stream,
    failed: Arc<AtomicBool>,
    sample_rate: u32,
    block: Option<u32>,
    is_wanted: bool,
}

impl AudioOutput {
    /// Opens a device. `make` creates the sound source for its sample rate; it is called again
    /// if the device refuses the wish and is opened with its own settings.
    pub fn open<R: Render>(wish: &OutputWish, make: impl Fn(f32) -> R) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let wanted = wish.device.as_ref().map(|wanted| find(&host, wanted));
        if let Some(Some(device)) = &wanted {
            let output = Self::open_device(device, wish, &make);
            if output.is_ok() {
                return output;
            }
        }
        // Unplugged, or it does not work: better another one than silence.
        let device = host.default_output_device().ok_or(AudioError::NoDevice)?;
        let output = Self::open_device(&device, wish, &make)?;
        Ok(Self {
            is_wanted: wanted.is_none(),
            ..output
        })
    }

    fn open_device<R: Render>(
        device: &cpal::Device,
        wish: &OutputWish,
        make: &impl Fn(f32) -> R,
    ) -> Result<Self, AudioError> {
        let first = choose(device, wish)
            .map_err(AudioError::from)
            .and_then(|(config, format)| Self::start(device, config, format, make));
        if first.is_ok() || (wish.sample_rate, wish.block) == (None, None) {
            return first;
        }
        let (config, format) = choose(device, &OutputWish::default())?;
        Self::start(device, config, format, make)
    }

    fn start<R: Render>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        format: SampleFormat,
        make: &impl Fn(f32) -> R,
    ) -> Result<Self, AudioError> {
        let sample_rate = config.sample_rate;
        let failed = Arc::new(AtomicBool::new(false));
        let source = make(sample_rate as f32);
        let stream = match format {
            SampleFormat::F32 => build::<f32, R>(device, config, source, &failed),
            SampleFormat::I32 => build::<i32, R>(device, config, source, &failed),
            SampleFormat::I16 => build::<i16, R>(device, config, source, &failed),
            SampleFormat::U16 => build::<u16, R>(device, config, source, &failed),
            other => return Err(AudioError::Format(other)),
        }?;
        stream.play()?;
        Ok(Self {
            block: match (stream.buffer_size().ok(), config.buffer_size) {
                // There it is only the size of the steps in which the store is filled.
                (Some(step), BufferSize::Fixed(store)) if cfg!(windows) => Some(step.max(store)),
                (block, _) => block,
            },
            _stream: stream,
            failed,
            sample_rate,
            is_wanted: true,
        })
    }

    /// False if another device plays because the wanted one is missing or refuses.
    pub fn is_wanted_device(&self) -> bool {
        self.is_wanted
    }

    /// Samples per block, if the system tells.
    pub fn block(&self) -> Option<u32> {
        self.block
    }

    /// True once the device has stopped working, for example because it was unplugged.
    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Samples per second.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

fn build<T, R>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut source: R,
    failed: &Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
    R: Render,
{
    let channels = usize::from(config.channels);
    let (mut left, mut right) = (vec![0.0; MAX_FRAMES], vec![0.0; MAX_FRAMES]);
    let failed = failed.clone();
    // The system starts the thread for the sound, so its place in recordings is made here.
    let mut recorded = soundify_profiling::prepare_thread("Audio");
    device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            // In debug builds any allocation in here ends the program.
            assert_no_alloc(|| {
                let _recorded = recorded.enter();
                soundify_profiling::zone!("Audio block");
                fill(data, channels, &mut source, &mut left, &mut right);
                soundify_profiling::frame_mark!("Audio block");
            });
        },
        move |error: cpal::Error| match error.kind() {
            // Short dropouts; the stream goes on.
            cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => {}
            _ => failed.store(true, Ordering::Relaxed),
        },
        None,
    )
}

/// Renders into interleaved device samples. Mono devices get the average of both sides;
/// channels beyond the second stay silent.
fn fill<T, R>(data: &mut [T], channels: usize, source: &mut R, left: &mut [f32], right: &mut [f32])
where
    T: SizedSample + FromSample<f32>,
    R: Render,
{
    let channels = channels.max(1);
    for chunk in data.chunks_mut(channels * left.len().max(1)) {
        let frames = chunk.len() / channels;
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        source.render(left, right);
        for ((frame, l), r) in chunk.chunks_mut(channels).zip(left).zip(right) {
            match frame {
                [mono] => *mono = T::from_sample((*l + *r) * 0.5),
                [first, second, rest @ ..] => {
                    *first = T::from_sample(*l);
                    *second = T::from_sample(*r);
                    rest.fill(T::EQUILIBRIUM);
                }
                [] => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Left counts up from 1, right is always -1.
    struct Counter(f32);

    impl Render for Counter {
        fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
            for l in left {
                self.0 += 1.0;
                *l = self.0;
            }
            right.fill(-1.0);
        }
    }

    fn run(channels: usize, frames: usize) -> Vec<f32> {
        let mut data = vec![9.0_f32; channels * frames];
        // Buffers shorter than the request, so it takes several rounds.
        let (mut l, mut r) = ([0.0; 3], [0.0; 3]);
        fill(&mut data, channels, &mut Counter(0.0), &mut l, &mut r);
        data
    }

    #[test]
    fn devices_are_known_by_their_name() {
        assert!(is_named("Box", "Box"));
        assert!(is_named("Box (hw:CARD=1,DEV=0)", "Box"));
        assert!(!is_named("Box 2", "Box"));
        assert!(!is_named("Box", "Box (2)"));
    }

    #[test]
    fn stereo_is_interleaved_without_gaps() {
        assert_eq!(run(2, 4), [1.0, -1.0, 2.0, -1.0, 3.0, -1.0, 4.0, -1.0]);
    }

    #[test]
    fn mono_and_surround_devices_work() {
        assert_eq!(run(1, 2), [0.0, 0.5]);
        assert_eq!(run(4, 1), [1.0, -1.0, 0.0, 0.0]);
        assert!(run(2, 0).is_empty());
    }
}
