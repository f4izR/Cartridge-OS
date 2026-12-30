use std::io::{self, Read, Write};

/// Sanity cap against a corrupt or hostile length prefix.
const MAX_MESSAGE_BYTES: i32 = 10 * 1024 * 1024;

pub fn write_message(stream: &mut impl Write, json: &str) -> io::Result<()> {
    stream.write_all(&(json.len() as i32).to_le_bytes())?;
    stream.write_all(json.as_bytes())?;
    stream.flush()
}

/// `None` when the other end closed early or sent a nonsensical length.
pub fn read_message(stream: &mut impl Read) -> Option<String> {
    let mut prefix = [0u8; 4];
    stream.read_exact(&mut prefix).ok()?;
    let length = i32::from_le_bytes(prefix);
    if length <= 0 || length > MAX_MESSAGE_BYTES {
        return None;
    }
    let mut payload = vec![0u8; length as usize];
    stream.read_exact(&mut payload).ok()?;
    Some(String::from_utf8_lossy(&payload).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_messages() {
        let mut wire = Vec::new();
        write_message(&mut wire, "héllo").unwrap();
        assert_eq!(&wire[..4], &[6, 0, 0, 0]);
        assert_eq!(read_message(&mut wire.as_slice()).as_deref(), Some("héllo"));
        assert_eq!(read_message(&mut &wire[..6]), None, "truncated body");
        assert_eq!(read_message(&mut &[0u8, 0, 0, 0][..]), None, "zero length");
        assert_eq!(read_message(&mut &[0xffu8, 0xff, 0xff, 0xff][..]), None, "negative length");
        assert_eq!(read_message(&mut &[0u8, 0, 0, 0x7f][..]), None, "over the cap");
    }
}
