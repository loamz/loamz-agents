//! Decode complete SSE lines. A network chunk can split a UTF-8 character.
use super::{Event, unreadable};
use loamz_agents_kernel::ModelError;

/// The most that is read without the end of a line: a whole answer is repeated in the last one.
const MAX_LINE: usize = 16 * 1024 * 1024;
#[derive(Default)]
pub(super) struct Lines {
    bytes: Vec<u8>,
    /// Where the next line begins.
    line_start: usize,
    /// Resume here instead of rescanning a partial line with every chunk.
    search_from: usize,
}

impl Lines {
    pub(super) fn add(&mut self, piece: &[u8]) -> Result<(), ModelError> {
        self.bytes.drain(..self.line_start);
        self.search_from -= self.line_start;
        self.line_start = 0;
        if self.bytes.len() + piece.len() > MAX_LINE {
            return Err(unreadable());
        }
        self.bytes.extend_from_slice(piece);
        Ok(())
    }

    /// The next whole event, if there is one.
    pub(super) fn next(&mut self) -> Result<Option<Event>, ModelError> {
        while let Some(end) = self.bytes[self.search_from..]
            .iter()
            .position(|b| *b == b'\n')
        {
            let line = &self.bytes[self.line_start..self.search_from + end];
            let event = line
                .trim_ascii()
                .strip_prefix(b"data:")
                .map(|data| serde_json::from_slice(data).map_err(|_| unreadable()));
            self.search_from += end + 1;
            self.line_start = self.search_from;
            if let Some(event) = event {
                return event.map(Some);
            }
        }
        self.search_from = self.bytes.len();
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_can_end_inside_a_character_and_the_next_can_contain_two_events()
    -> Result<(), ModelError> {
        let mut lines = Lines::default();
        let input = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"café\"}\ndata: {\"type\":\"other\"}\n";
        let split = input.find('é').unwrap_or_default() + 1;
        let (first, second) = input.as_bytes().split_at(split);
        lines.add(first)?;
        assert!(lines.next()?.is_none());
        lines.add(second)?;
        assert!(matches!(lines.next()?, Some(Event::Text { delta }) if delta == "café"));
        assert!(matches!(lines.next()?, Some(Event::Other)));
        assert!(lines.next()?.is_none());
        Ok(())
    }
}
