//! Cutting a document into passages a question can be matched to. Paragraphs are packed together up to a size; a paragraph that is too
//! long is cut at sentence ends; neighbouring chunks share their last sentence(s) so an answer that straddles a cut is still found. Plain
//! string work written here (no dependency): the input is a person's own text and nothing in this needs more than a page of code.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Its place in the document, from 0.
    pub position: usize,
    pub text: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Chunker {
    /// The most characters in a chunk (a single sentence longer than this is kept whole).
    pub max_chars: usize,
    /// How many whole sentences or paragraphs a chunk repeats from the one before.
    pub overlap_units: usize,
}

impl Default for Chunker {
    fn default() -> Self {
        Self {
            max_chars: 1200,
            overlap_units: 1,
        }
    }
}

/// The sentences of a paragraph: cut after `.`, `!` or `?` that is followed by a space or the end.
fn sentences(paragraph: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = paragraph.as_bytes();
    for (i, c) in paragraph.char_indices() {
        if matches!(c, '.' | '!' | '?') && bytes.get(i + 1).is_none_or(u8::is_ascii_whitespace) {
            let end = i + c.len_utf8();
            let s = paragraph[start..end].trim();
            if !s.is_empty() {
                out.push(s);
            }
            start = end;
        }
    }
    let rest = paragraph[start..].trim();
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

impl Chunker {
    /// The chunks of `text` (plain text or Markdown), in order. Empty text gives none.
    #[must_use]
    pub fn chunks(&self, text: &str) -> Vec<Chunk> {
        let units: Vec<&str> = text
            .split("\n\n")
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .flat_map(|p| {
                if p.chars().count() <= self.max_chars {
                    vec![p]
                } else {
                    sentences(p)
                }
            })
            .collect();
        let mut out: Vec<Chunk> = Vec::new();
        let mut current: Vec<&str> = Vec::new();
        let mut length = 0;
        for unit in units {
            let n = unit.chars().count();
            if !current.is_empty() && length + n + 1 > self.max_chars {
                out.push(Chunk {
                    position: out.len(),
                    text: current.join("\n\n"),
                });
                let keep = current.len().saturating_sub(self.overlap_units);
                current.drain(..keep);
                length = current.iter().map(|s| s.chars().count() + 1).sum();
            }
            current.push(unit);
            length += n + 1;
        }
        if !current.is_empty() {
            out.push(Chunk {
                position: out.len(),
                text: current.join("\n\n"),
            });
        }
        out
    }
}
