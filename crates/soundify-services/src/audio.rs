//! Sound output through the system's default device.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use assert_no_alloc::assert_no_alloc;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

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

/// A running output. Dropping it stops the sound.
pub struct AudioOutput {
    _stream: cpal::Stream,
    failed: Arc<AtomicBool>,
    sample_rate: u32,
}

impl AudioOutput {
    /// Opens the default device with its own settings. `make` creates the sound source for
    /// the device's sample rate.
    pub fn open<R: Render>(make: impl FnOnce(f32) -> R) -> Result<Self, AudioError> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(AudioError::NoDevice)?;
        let supported = device.default_output_config()?;
        let config = supported.config();
        let sample_rate = config.sample_rate;
        let failed = Arc::new(AtomicBool::new(false));
        let source = make(sample_rate as f32);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32, R>(&device, config, source, &failed),
            SampleFormat::I32 => build::<i32, R>(&device, config, source, &failed),
            SampleFormat::I16 => build::<i16, R>(&device, config, source, &failed),
            SampleFormat::U16 => build::<u16, R>(&device, config, source, &failed),
            other => return Err(AudioError::Format(other)),
        }?;
        stream.play()?;
        Ok(Self {
            _stream: stream,
            failed,
            sample_rate,
        })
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
