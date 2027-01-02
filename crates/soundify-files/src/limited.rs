//! Reading files that may be anything.

use std::io::{self, Read};
use std::path::Path;

/// Reads a whole file. None if it has more than `most` bytes, also if it grows meanwhile.
pub fn read_within(path: &Path, most: u64) -> io::Result<Option<Vec<u8>>> {
    // Opening a pipe would wait for somebody who writes.
    let about = std::fs::metadata(path)?;
    if !about.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    if about.len() > most {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(about.len() as usize);
    let file = std::fs::File::open(path)?;
    file.take(most + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= most).then_some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_up_to_the_limit_are_read() {
        let path = std::env::temp_dir().join(format!("soundify-limit-{}", std::process::id()));
        std::fs::write(&path, "1234").unwrap();
        assert_eq!(read_within(&path, 4).unwrap().unwrap(), b"1234");
        assert!(read_within(&path, 3).unwrap().is_none());
        std::fs::remove_file(&path).unwrap();
        assert!(read_within(&path, 4).is_err());
        assert!(read_within(&std::env::temp_dir(), 4).is_err());
    }

    /// The system says that this file is empty.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_size_that_is_not_true_does_not_help() {
        let path = Path::new("/proc/self/status");
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        assert!(read_within(path, 10).unwrap().is_none());
    }
}
