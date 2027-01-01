//! What samplers note in AIFF files: the key of a recording and its loop. The sound itself is
//! read by `decode`.

/// Plays a loop from its beginning to its end, over and over. 2 would be to and fro.
const FORWARD: u16 = 1;

/// The key in the part named "INST".
pub fn noted_key(bytes: &[u8]) -> Option<u8> {
    let key = *chunk(bytes, b"INST")?.first()?;
    // As in WAV files: 0 is what programs write that do not know it.
    Some(key).filter(|k| (1..=127).contains(k))
}

/// First and last (not included) sample of the loop for a held key. "INST" names two markers,
/// "MARK" says where they are.
pub fn noted_loop(bytes: &[u8]) -> Option<[usize; 2]> {
    let instrument = chunk(bytes, b"INST")?;
    if number(instrument, 8)? != FORWARD {
        return None;
    }
    let markers = chunk(bytes, b"MARK")?;
    let start = marker(markers, number(instrument, 10)?)?;
    let end = marker(markers, number(instrument, 12)?)?;
    (end > start).then_some([start, end])
}

/// The place of a marker in samples.
fn marker(markers: &[u8], wanted: u16) -> Option<usize> {
    let count = number(markers, 0)?;
    let mut rest = markers.get(2..)?;
    for _ in 0..count {
        // Its number, its place, the length of its name, the name; together an even length.
        let name = usize::from(*rest.get(6)?);
        if number(rest, 0)? == wanted {
            let place = rest.get(2..)?.first_chunk()?;
            return usize::try_from(u32::from_be_bytes(*place)).ok();
        }
        rest = rest.get((7 + name).next_multiple_of(2)..)?;
    }
    None
}

fn number(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// The content of a part of the file.
fn chunk<'a>(bytes: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    if !bytes.starts_with(b"FORM") || !matches!(bytes.get(8..12)?, b"AIFF" | b"AIFC") {
        return None;
    }
    let mut rest = bytes.get(12..)?;
    loop {
        let (id, after) = rest.split_first_chunk::<4>()?;
        let (len, after) = after.split_first_chunk::<4>()?;
        let len = u32::from_be_bytes(*len) as usize;
        let content = &after[..len.min(after.len())];
        if id == wanted {
            return Some(content);
        }
        rest = after.get(content.len() + len % 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::parse_recording;

    const TONE: &[u8] = include_bytes!("../tests/sounds/tone.aiff");

    fn with_chunks(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut file = TONE.to_vec();
        for (id, content) in chunks {
            file.extend(*id);
            file.extend((content.len() as u32).to_be_bytes());
            file.extend(*content);
            file.extend(&[0][..content.len() % 2]);
        }
        let len = file.len() as u32 - 8;
        file[4..8].copy_from_slice(&len.to_be_bytes());
        file
    }

    /// Key 57; the loop goes from marker 7 to marker 2.
    fn instrument() -> [u8; 20] {
        let mut chunk = [0; 20];
        (chunk[0], chunk[9], chunk[11], chunk[13]) = (57, 1, 7, 2);
        chunk
    }

    /// Marker 2 at 900 with the name "end", marker 7 at 300 with the name "go".
    const MARKERS: &[u8] = b"\0\x02\0\x02\0\0\x03\x84\x03end\0\x07\0\0\x01\x2c\x02go\0";

    #[test]
    fn key_and_loop_of_a_recording_are_read() {
        let file = with_chunks(&[
            (b"NAME", b"odd"),
            (b"INST", &instrument()),
            (b"MARK", MARKERS),
        ]);
        let sound = parse_recording("a", &file, 9.0).unwrap();
        assert_eq!((sound.root, sound.looped), (Some(57), Some([300, 900])));
        assert_eq!(sound.frames.len(), 4410);
        let plain = parse_recording("a", TONE, 9.0).unwrap();
        assert_eq!((plain.root, plain.looped), (None, None));
        assert_eq!(plain.frames, sound.frames);
    }

    #[test]
    fn nonsense_is_left_out() {
        for key in [0, 128, 255] {
            let mut inst = instrument();
            inst[0] = key;
            assert_eq!(noted_key(&with_chunks(&[(b"INST", &inst)])), None);
        }
        let looped = |change: fn(&mut [u8; 20]), markers: &[u8]| {
            let mut inst = instrument();
            change(&mut inst);
            noted_loop(&with_chunks(&[(b"INST", &inst), (b"MARK", markers)]))
        };
        assert_eq!(looped(|_| (), MARKERS), Some([300, 900]));
        assert_eq!(looped(|i| i[9] = 0, MARKERS), None, "switched off");
        assert_eq!(looped(|i| i[11] = 9, MARKERS), None, "no such marker");
        assert_eq!(looped(|i| i[11] = 2, MARKERS), None, "no length");
        for len in 0..MARKERS.len() {
            // Without the whole list there is at most no loop, never a crash.
            looped(|_| (), &MARKERS[..len]);
        }
        let file = with_chunks(&[(b"INST", &instrument()), (b"MARK", MARKERS)]);
        for len in 0..file.len() {
            noted_loop(&file[..len]);
            noted_key(&file[..len]);
        }
    }
}
