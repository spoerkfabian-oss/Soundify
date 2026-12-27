//! Reading MP3, FLAC, OGG (Vorbis) and AIFF files.

use std::io::Cursor;

use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::TrackType;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::Duration;

use crate::wav::WavError;

/// Samples per second, and left and right (the same for files with one channel).
pub type Decoded = (u32, Vec<[f32; 2]>);

/// Never more samples than this, whatever rate a file claims: 30 seconds at 384 kHz.
const MAX_FRAMES: usize = 30 * 384_000;

/// Files with more channels are damaged or hostile: they would take very much memory.
const MAX_CHANNELS: usize = 32;

/// Reads the beginning of a file; `longest` gives its length in samples for a rate. Damaged
/// places are left out.
pub fn decode(bytes: &[u8], longest: impl Fn(u32) -> usize) -> Result<Decoded, WavError> {
    // The library stumbles over some damaged files (an overflow in `symphonia-format-riff`
    // 0.6.1). Nothing outside of the closure can be left half done.
    let work = std::panic::AssertUnwindSafe(|| decode_trusting(bytes, longest));
    std::panic::catch_unwind(work)
        .unwrap_or_else(|_| Err(Error::DecodeError("damaged file").into()))
}

fn decode_trusting(bytes: &[u8], longest: impl Fn(u32) -> usize) -> Result<Decoded, WavError> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
    let mut file = symphonia::default::get_probe().probe(
        &Hint::new(),
        source,
        Default::default(),
        Default::default(),
    )?;
    let track = file
        .default_track(TrackType::Audio)
        .ok_or(WavError::Empty)?;
    let id = track.id;
    let kind = track.codec_params.as_ref().and_then(|p| p.audio());
    let kind = kind.ok_or(WavError::Empty)?;
    if kind.channels.as_ref().map_or(0, |c| c.count()) > MAX_CHANNELS {
        return Err(Error::Unsupported("too many channels").into());
    }
    // Without a note of its length in the file, the length of an MP3 is guessed from its
    // beginning, and everything behind it would be cut off.
    let guessed = kind.codec == CODEC_ID_MP3 && track.delay.is_none();
    let mut decoder =
        symphonia::default::get_codecs().make_audio_decoder(kind, &Default::default())?;

    let mut frames = Vec::new();
    let mut rate = None;
    let mut part: Vec<f32> = Vec::new();
    // A file that ends too early still has a beginning.
    while let Ok(Some(mut packet)) = file.next_packet() {
        if packet.track_id != id {
            continue;
        }
        if guessed {
            packet.trim_end = Duration::ZERO;
        }
        let sound = match decoder.decode(&packet) {
            Ok(sound) => sound,
            Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
            Err(_) => break,
        };
        let channels = sound.spec().channels().count();
        if channels == 0 || sound.is_empty() {
            continue;
        }
        let first = *rate.get_or_insert(sound.spec().rate());
        // Another sound behind the first one.
        if sound.spec().rate() != first {
            break;
        }
        sound.copy_to_vec_interleaved(&mut part);
        let both = part
            .chunks_exact(channels)
            .map(|c| [c[0], c[usize::from(channels > 1)]]);
        frames.extend(both);
        let longest = longest(first).min(MAX_FRAMES);
        if frames.len() >= longest {
            frames.truncate(longest);
            break;
        }
    }
    match rate {
        Some(rate) if !frames.is_empty() => Ok((rate, frames)),
        _ => Err(WavError::Empty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [(&str, &[u8]); 4] = [
        ("mp3", include_bytes!("../tests/sounds/tone.mp3")),
        ("flac", include_bytes!("../tests/sounds/tone.flac")),
        ("ogg", include_bytes!("../tests/sounds/tone.ogg")),
        ("aiff", include_bytes!("../tests/sounds/tone.aiff")),
    ];

    /// All files hold 0.1 s of a sine with 441 Hz: left 0.5, right 0.125.
    #[test]
    fn every_kind_is_read_with_both_sides_its_length_and_its_beginning() {
        for (kind, bytes) in FILES {
            let (rate, frames) = decode(bytes, |_| usize::MAX).unwrap();
            assert_eq!(rate, 44_100, "{kind}");
            assert_eq!(frames.len(), 4410, "{kind}");
            for (i, [left, right]) in frames.iter().enumerate().skip(1000).take(2000) {
                let wave = (std::f32::consts::TAU * i as f32 / 100.0).sin();
                assert!((left - 0.5 * wave).abs() < 0.03, "{kind} {i}: {left}");
                assert!((right - 0.125 * wave).abs() < 0.03, "{kind} {i}: {right}");
            }
        }
    }

    /// 0.6 s of noise and 1.4 s of silence, with a changing bit rate and no note of its length.
    #[test]
    fn an_mp3_without_its_length_is_read_to_the_end() {
        let bytes = include_bytes!("../tests/sounds/no-length.mp3");
        let (_, frames) = decode(bytes, |_| usize::MAX).unwrap();
        assert!((88_200..92_000).contains(&frames.len()), "{}", frames.len());
    }

    #[test]
    fn a_file_with_countless_channels_is_refused() {
        let mut bytes = FILES[3].1.to_vec();
        let at = bytes.windows(4).position(|w| w == b"COMM").unwrap() + 8;
        bytes[at..at + 2].copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(decode(&bytes, |_| 1000).is_err());
    }

    #[test]
    fn long_files_are_cut() {
        for (kind, bytes) in FILES {
            let (_, frames) = decode(bytes, |rate| rate as usize / 100).unwrap();
            assert_eq!(frames.len(), 441, "{kind}");
        }
    }

    #[test]
    fn broken_files_are_refused_without_a_crash() {
        assert!(decode(b"", |_| 1000).is_err());
        assert!(decode(b"not a sound at all", |_| 1000).is_err());
        for (kind, bytes) in FILES {
            for end in (0..bytes.len()).step_by(97) {
                let _ = decode(&bytes[..end], |_| 100_000);
            }
            // The headers and some places behind them.
            for i in (0..300).chain((300..bytes.len()).step_by(211)) {
                for value in [0, 1, 0x7f, 0x80, 0xff] {
                    let mut bad = bytes.to_vec();
                    bad[i] = value;
                    if let Ok((_, frames)) = decode(&bad, |_| 100_000) {
                        assert!(frames.len() <= 100_000, "{kind}");
                    }
                }
            }
        }
    }
}
