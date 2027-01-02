//! Reading saved JSON texts, which may come from strangers.

use serde_json::Value;

use crate::own_table::LoadError;

/// A large sound has some thousand entries; its recordings count as one each.
const MAX_ENTRIES: usize = 1_000_000;

/// Reads a text. One with countless entries is refused before it takes many times its size in
/// memory.
pub(crate) fn read_json(text: &str) -> Result<Value, LoadError> {
    if entries(text) > MAX_ENTRIES {
        return Err(LoadError::Damaged);
    }
    serde_json::from_str(text).map_err(|_| LoadError::Damaged)
}

/// Commas, lists and groups outside of quoted texts.
fn entries(text: &str) -> usize {
    let (mut count, mut quoted, mut escaped) = (0, false, false);
    for byte in text.bytes() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = quoted,
            b'"' => quoted = !quoted,
            b',' | b'[' | b'{' if !quoted => count += 1,
            _ => {}
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_with_countless_entries_are_refused() {
        assert_eq!(entries(r#"{"a,\\\",,": [1, 2, "x,\\", 3], "b": 1}"#), 6);
        let list = |count: usize| format!("[{}0]", "0,".repeat(count));
        assert!(read_json(&list(MAX_ENTRIES - 1)).is_ok());
        assert_eq!(read_json(&list(MAX_ENTRIES)), Err(LoadError::Damaged));
        let nested = format!("[{}0]", "[[[[0]]]],".repeat(MAX_ENTRIES / 4));
        assert_eq!(read_json(&nested), Err(LoadError::Damaged));
        // A recording may hold as many letters as it likes.
        let long = format!("[\"{}\"]", ",".repeat(2 * MAX_ENTRIES));
        assert!(read_json(&long).is_ok());
        assert_eq!(read_json(&"[".repeat(100_000)), Err(LoadError::Damaged));
    }
}
