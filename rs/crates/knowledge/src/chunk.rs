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
    /// The most characters in a chunk.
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

fn bounded_segments(unit: &str, cap: usize) -> impl Iterator<Item = &str> {
    let mut rest = unit;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest.char_indices().nth(cap).map_or(rest.len(), |(i, _)| i);
        let (head, tail) = rest.split_at(end);
        rest = tail;
        Some(head)
    })
}

fn joined_length(units: &[&str]) -> usize {
    units.iter().map(|s| s.chars().count()).sum::<usize>() + units.len().saturating_sub(1) * 2
}

impl Chunker {
    /// The chunks of `text` (plain text or Markdown), in order. Empty text gives none.
    #[must_use]
    pub fn chunks(&self, text: &str) -> Vec<Chunk> {
        let max = self.max_chars.max(1);
        let units = text
            .split("\n\n")
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .flat_map(|p| {
                if p.chars().count() <= max {
                    vec![p]
                } else {
                    sentences(p)
                }
            })
            .flat_map(|unit| bounded_segments(unit, max));

        let mut out: Vec<Chunk> = Vec::new();
        let mut current: Vec<&str> = Vec::new();
        let mut length = 0;
        for unit in units {
            let n = unit.chars().count();
            if !current.is_empty() && length + 2 + n > max {
                out.push(Chunk {
                    position: out.len(),
                    text: current.join("\n\n"),
                });

                let keep = current.len().saturating_sub(self.overlap_units);
                current.drain(..keep);
                length = joined_length(&current);
                while !current.is_empty() && length + 2 + n > max {
                    length = joined_length(&current[1..]);
                    current.remove(0);
                }
            }
            if !current.is_empty() {
                length += 2;
            }
            current.push(unit);
            length += n;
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
