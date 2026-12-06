//! The bearer token the service and its caller share, read from a file.

use std::path::Path;

pub struct Token(pub(crate) String);

impl Token {
    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        use std::io::Read;
        let mut raw = String::new();
        std::fs::File::open(path)?
            .take(1025)
            .read_to_string(&mut raw)?;
        let value = raw.trim_end_matches(['\r', '\n']);
        if raw.len() > 1024
            || value.len() < 32
            || !value.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/' | b'=')
            })
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid sandbox bearer token file",
            ));
        }
        raw.truncate(value.len());
        Ok(Self(raw))
    }

    pub(crate) fn value(&self) -> &str {
        &self.0
    }
}
