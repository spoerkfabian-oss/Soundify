//! Reading sound files (WAV here, all others with [`decode`]) and writing WAV files. Files come from anywhere, so nothing in them is trusted.

use std::io::Cursor;
use std::path::Path;

use crate::aiff;
use crate::decode::decode;
use crate::limited::read_within;

/// Larger files are certainly neither wavetables nor single sounds.
const MAX_BYTES: u64 = 100_000_000;
/// Longer recordings are cut: 4096 cycles of the usual length.
const MAX_SAMPLES: usize = 4096 * USUAL_CYCLE;
/// Samples per cycle in the wavetable files of most synthesizers.
const USUAL_CYCLE: usize = 2048;
/// Files up to this length are taken for one cycle: a longer one would be a tone below 6 Hz.
const LONGEST_SINGLE_CYCLE: usize = 8192;

/// Longest cycle that can be chosen or noted in a file. Cutting into longer ones would make
/// the window wait.
pub const LONGEST_CYCLE: usize = 16_384;

/// Why a file cannot be read or written.
#[derive(Debug, thiserror::Error)]
pub enum WavError {
    /// The system refused.
    #[error("cannot open the file: {0}")]
    Io(#[from] std::io::Error),
    /// Not a WAV file, or a kind that is not supported.
    #[error("not a WAV file that Soundify can read: {0}")]
    Format(#[from] hound::Error),
    /// Not a sound file, or a kind that is not supported.
    #[error("not a sound file that Soundify can read (WAV, AIFF, FLAC, MP3 or OGG): {0}")]
    Decode(#[from] symphonia::core::errors::Error),
    /// More than [`MAX_BYTES`].
    #[error("the file is too large (more than 100 MB)")]
    TooLarge,
    /// No sound in it.
    #[error("the file contains no sound")]
    Empty,
}

/// A sound read from a file.
#[derive(Debug, Clone, PartialEq)]
pub struct WavSound {
    /// File name without its ending.
    pub name: String,
    /// The first channel.
    pub samples: Vec<f32>,
    /// Samples per cycle: as noted in the file, otherwise guessed from its length.
    pub cycle_len: usize,
}

/// A recording read from a file, to be played as it is.
#[derive(Debug, Clone, PartialEq)]
pub struct WavRecording {
    /// File name without its ending.
    pub name: String,
    /// Samples per second.
    pub rate: u32,
    /// Left and right; the same for files with one channel.
    pub frames: Vec<[f32; 2]>,
    /// The key it was recorded at, if the file says so.
    pub root: Option<u8>,
    /// First and last (not included) sample of a loop, if the file notes one.
    pub looped: Option<[usize; 2]>,
}

/// Reads the first channel of a sound file.
pub fn read(path: &Path) -> Result<WavSound, WavError> {
    let (name, bytes) = load(path)?;
    parse(&name, &bytes)
}

/// Reads the first two channels and `seconds` of a sound file.
pub fn read_recording(path: &Path, seconds: f32) -> Result<WavRecording, WavError> {
    let (name, bytes) = load(path)?;
    parse_recording(&name, &bytes, seconds)
}

fn load(path: &Path) -> Result<(String, Vec<u8>), WavError> {
    let bytes = read_within(path, MAX_BYTES)?.ok_or(WavError::TooLarge)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    Ok((name.into_owned(), bytes))
}

fn is_wav(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF")
}

type Reader = hound::WavReader<Cursor<Vec<u8>>>;

/// The first `count` samples, one channel after the other in turn.
fn samples(mut reader: Reader, count: usize) -> Result<Vec<f32>, WavError> {
    let spec = reader.spec();
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .take(count)
            .collect::<Result<Vec<_>, _>>()?,
        hound::SampleFormat::Int => {
            let full_scale = (f32::from(spec.bits_per_sample.clamp(1, 32)) - 1.0).exp2();
            reader
                .samples::<i32>()
                .take(count)
                .map(|s| Ok(s? as f32 / full_scale))
                .collect::<Result<_, hound::Error>>()?
        }
    };
    if samples.is_empty() {
        return Err(WavError::Empty);
    }
    Ok(samples)
}

fn channels(reader: &Reader) -> usize {
    usize::from(reader.spec().channels.max(1))
}

fn parse(name: &str, bytes: &[u8]) -> Result<WavSound, WavError> {
    if !is_wav(bytes) {
        let (_, frames) = decode(bytes, |_| MAX_SAMPLES)?;
        return Ok(WavSound {
            name: name.to_owned(),
            cycle_len: guess_cycle_len(frames.len()),
            samples: frames.into_iter().map(|[left, _]| left).collect(),
        });
    }
    let reader = Reader::new(Cursor::new(essential(bytes)))?;
    let channels = channels(&reader);
    let all = samples(reader, MAX_SAMPLES * channels)?;
    let samples: Vec<f32> = all.into_iter().step_by(channels).collect();
    Ok(WavSound {
        name: name.to_owned(),
        cycle_len: noted_cycle_len(bytes).unwrap_or_else(|| guess_cycle_len(samples.len())),
        samples,
    })
}

pub(crate) fn parse_recording(
    name: &str,
    bytes: &[u8],
    seconds: f32,
) -> Result<WavRecording, WavError> {
    /// No recording has more samples per second, whatever it claims.
    const HIGHEST_RATE: u32 = 384_000;
    let longest = |rate: u32| (seconds * rate.min(HIGHEST_RATE) as f32) as usize;
    if !is_wav(bytes) {
        let (rate, frames) = decode(bytes, longest)?;
        return Ok(WavRecording {
            name: name.to_owned(),
            rate,
            frames,
            root: aiff::noted_key(bytes),
            looped: aiff::noted_loop(bytes),
        });
    }
    let reader = Reader::new(Cursor::new(essential(bytes)))?;
    let (channels, rate) = (channels(&reader), reader.spec().sample_rate);
    let all = samples(reader, longest(rate).saturating_mul(channels))?;
    let frames = all
        .chunks_exact(channels)
        .map(|c| [c[0], c[usize::from(channels > 1)]])
        .collect();
    Ok(WavRecording {
        name: name.to_owned(),
        rate,
        frames,
        root: noted_key(bytes),
        looped: noted_loop(bytes),
    })
}

/// The key that samplers note in a chunk named "smpl".
fn noted_key(bytes: &[u8]) -> Option<u8> {
    let (_, content) = chunks(bytes).find(|(id, _)| *id == b"smpl")?;
    let key = u32::from_le_bytes(*content.get(12..)?.first_chunk()?);
    // Many programs write 0 when they do not know it.
    u8::try_from(key).ok().filter(|k| (1..=127).contains(k))
}

/// The first loop in the chunk named "smpl".
fn noted_loop(bytes: &[u8]) -> Option<[usize; 2]> {
    let (_, content) = chunks(bytes).find(|(id, _)| *id == b"smpl")?;
    let number = |at: usize| Some(u32::from_le_bytes(*content.get(at..)?.first_chunk()?) as usize);
    // Count of loops; then number, kind, first and last sample of the first one.
    let (count, start, end) = (number(28)?, number(44)?, number(48)?);
    (count > 0 && end > start).then_some([start, end + 1])
}

fn guess_cycle_len(samples: usize) -> usize {
    if samples > USUAL_CYCLE && samples.is_multiple_of(USUAL_CYCLE) {
        USUAL_CYCLE
    } else if samples <= LONGEST_SINGLE_CYCLE {
        samples
    } else {
        USUAL_CYCLE
    }
}

/// The parts of a WAV file: name and content. Stops at the first that makes no sense; the
/// content of a file that ends too early is shorter.
fn chunks(bytes: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    /// Before the first chunk: "RIFF", the length and "WAVE".
    const HEADER: usize = 12;
    let mut rest = bytes.get(HEADER..).unwrap_or(&[]);
    std::iter::from_fn(move || {
        let (id, after) = rest.split_first_chunk::<4>()?;
        let (len, after) = after.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len) as usize;
        let content = &after[..len.min(after.len())];
        // Chunks start at even places.
        rest = after.get(content.len() + len % 2..).unwrap_or(&[]);
        Some((id, content))
    })
}

/// The same file with nothing but the format and the sound. `hound` cannot read files with
/// other chunks of odd length, nor files that end too early.
fn essential(bytes: &[u8]) -> Vec<u8> {
    let find = |name: &[u8; 4]| chunks(bytes).find(|(id, _)| *id == name).map(|(_, c)| c);
    let (Some(format), Some(sound)) = (find(b"fmt "), find(b"data")) else {
        // `hound` finds the right words for what is wrong.
        return bytes.to_vec();
    };
    // Bytes of one sample of all channels.
    let block = format
        .get(12..14)
        .map_or(1, |b| usize::from(u16::from_le_bytes([b[0], b[1]])).max(1));
    let sound = &sound[..sound.len() - sound.len() % block];
    // Plain numbers need no more than 16 bytes. Some programs add empty ones, which `hound`
    // refuses.
    let format = match format {
        [1 | 3, 0, ..] => &format[..format.len().min(16)],
        _ => format,
    };
    let mut out = bytes[..12].to_vec();
    for (id, content) in [(b"fmt ", format), (b"data", sound)] {
        out.extend(id);
        out.extend((content.len() as u32).to_le_bytes());
        out.extend(content);
    }
    let len = out.len() as u32 - 8;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    out
}

/// The cycle length that Serum and others note in a chunk named "clm ", as in
/// `<!>2048 10000000 wavetable`.
fn noted_cycle_len(bytes: &[u8]) -> Option<usize> {
    let (_, content) = chunks(bytes).find(|(id, _)| *id == b"clm ")?;
    let text = content.strip_prefix(b"<!>")?;
    let digits = text.iter().take_while(|b| b.is_ascii_digit()).count();
    let number: usize = std::str::from_utf8(&text[..digits]).ok()?.parse().ok()?;
    (2..=LONGEST_CYCLE).contains(&number).then_some(number)
}

/// Writes 32-bit float samples; with several channels they take turns.
pub fn write(
    path: &Path,
    sample_rate: u32,
    channels: u16,
    samples: impl IntoIterator<Item = f32>,
) -> Result<(), WavError> {
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for sample in samples {
        writer.write_sample(sample)?;
    }
    Ok(writer.finalize()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(spec: hound::WavSpec, samples: &[i32]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
        for s in samples {
            match spec.sample_format {
                hound::SampleFormat::Int => w.write_sample(*s).unwrap(),
                hound::SampleFormat::Float => w.write_sample(*s as f32).unwrap(),
            }
        }
        w.finalize().unwrap();
        out.into_inner()
    }

    fn spec(channels: u16, bits: u16) -> hound::WavSpec {
        hound::WavSpec {
            channels,
            sample_rate: 44_100,
            bits_per_sample: bits,
            sample_format: hound::SampleFormat::Int,
        }
    }

    fn with_chunk(mut wav: Vec<u8>, id: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut chunk = id.to_vec();
        chunk.extend((content.len() as u32).to_le_bytes());
        chunk.extend(content);
        chunk.resize(chunk.len().next_multiple_of(2), 0);
        // In front of all others, as Serum does.
        wav.splice(12..12, chunk);
        let len = wav.len() as u32 - 8;
        wav[4..8].copy_from_slice(&len.to_le_bytes());
        wav
    }

    #[test]
    fn all_usual_sample_formats_are_read_at_full_level() {
        for bits in [8, 16, 24, 32] {
            let half = 1 << (bits - 2);
            let sound = parse("a", &file(spec(1, bits), &[half, -half, 0])).unwrap();
            assert_eq!(sound.samples, [0.5, -0.5, 0.0], "{bits} bits");
        }
        let float = hound::WavSpec {
            sample_format: hound::SampleFormat::Float,
            ..spec(1, 32)
        };
        assert_eq!(
            parse("a", &file(float, &[1, -1])).unwrap().samples,
            [1.0, -1.0]
        );
    }

    #[test]
    fn a_format_with_empty_bytes_is_read() {
        let mut wav = file(spec(1, 16), &[16_384, -16_384]);
        assert_eq!(&wav[12..16], b"fmt ");
        let len = u32::from_le_bytes(*wav[16..].first_chunk().unwrap()) as usize;
        wav.splice(20 + 16..20 + len, [0; 4]);
        wav[16..20].copy_from_slice(&20_u32.to_le_bytes());
        assert_eq!(parse("a", &wav).unwrap().samples, [0.5, -0.5]);
    }

    #[test]
    fn a_loop_that_the_file_notes_is_found() {
        let mut smpl = vec![0; 60];
        for (at, number) in [(12, 60_u32), (28, 1), (44, 5), (48, 9)] {
            smpl[at..at + 4].copy_from_slice(&number.to_le_bytes());
        }
        let wav = file(spec(1, 16), &[1; 20]);
        let read = |smpl: &[u8]| parse_recording("a", &with_chunk(wav.clone(), b"smpl", smpl), 9.0);
        assert_eq!(read(&smpl).unwrap().looped, Some([5, 10]));
        assert_eq!(read(&smpl[..46]).unwrap().looped, None);
    }

    #[test]
    fn only_the_first_channel_counts() {
        let sound = parse("a", &file(spec(2, 16), &[16384, 1, -16384, 2])).unwrap();
        assert_eq!(sound.samples, [0.5, -0.5]);
    }

    #[test]
    fn a_recording_keeps_both_sides_its_rate_and_its_key() {
        let wav = file(spec(2, 16), &[16384, 8192, -16384, 0]);
        let sound = parse_recording("a", &wav, 1.0).unwrap();
        assert_eq!(sound.frames, [[0.5, 0.25], [-0.5, 0.0]]);
        assert_eq!((sound.rate, sound.root), (44_100, None));
        let mut chunk = [0; 36];
        chunk[12] = 48;
        let noted = with_chunk(wav, b"smpl", &chunk);
        assert_eq!(parse_recording("a", &noted, 1.0).unwrap().root, Some(48));
        for (cut, root) in [(13, None), (16, Some(48))] {
            let noted = with_chunk(file(spec(1, 16), &[16384]), b"smpl", &chunk[..cut]);
            let sound = parse_recording("a", &noted, 1.0).unwrap();
            assert_eq!((sound.root, sound.frames[0]), (root, [0.5; 2]));
        }
        let long = file(spec(1, 16), &[1; 44_100]);
        assert_eq!(
            parse_recording("a", &long, 0.1).unwrap().frames.len(),
            4_410
        );
    }

    #[test]
    fn the_cycle_length_is_noted_or_guessed() {
        let wav = |len: usize| file(spec(1, 16), &vec![1; len]);
        let len = |bytes: &[u8]| parse("a", bytes).unwrap().cycle_len;
        assert_eq!(len(&wav(600)), 600);
        assert_eq!(len(&wav(2048)), 2048);
        assert_eq!(len(&wav(4096)), 2048);
        assert_eq!(len(&wav(20_000)), 2048);
        let noted = with_chunk(wav(4096), b"clm ", b"<!>1024 10000000 wavetable");
        assert_eq!(len(&noted), 1024);
        assert_eq!(len(&with_chunk(noted, b"junk", b"odd")), 1024);
        for nonsense in [&b"<!>0"[..], b"<!>", b"", b"<!>99999999999999999999999"] {
            assert_eq!(len(&with_chunk(wav(600), b"clm ", nonsense)), 600);
        }
    }

    #[test]
    fn broken_files_are_refused_without_a_crash() {
        assert!(matches!(
            parse("a", &file(spec(1, 16), &[])),
            Err(WavError::Empty)
        ));
        assert!(parse("a", b"").is_err());
        assert!(parse("a", b"not a sound at all").is_err());
        // One that ends too early still has a beginning.
        let short = &file(spec(1, 16), &[16384; 100])[..60];
        assert_eq!(parse("a", short).unwrap().samples, [0.5; 8]);
        let good = with_chunk(file(spec(2, 24), &[5; 40]), b"clm ", b"<!>8 x");
        for end in 0..good.len() {
            let _ = parse("a", &good[..end]);
            let _ = parse_recording("a", &good[..end], 1.0);
        }
        // Every byte once with several other values.
        for i in 0..good.len() {
            for value in [0, 1, 2, 7, 0x7f, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[i] = value;
                let _ = parse("a", &bad);
                let _ = parse_recording("a", &bad, 1.0);
            }
        }
    }

    #[test]
    fn a_written_file_can_be_read() {
        let path = std::env::temp_dir().join(format!("soundify-{}.wav", std::process::id()));
        write(&path, 44_100, 1, [0.25, -1.0]).unwrap();
        let sound = read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(sound.samples, [0.25, -1.0]);
        assert!(sound.name.starts_with("soundify-"));
        assert!(matches!(read(&path), Err(WavError::Io(_))));
    }
}
