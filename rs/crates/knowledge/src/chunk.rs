//! Cutting a document into passages a question can be matched to. Paragraphs are packed together up to a size; a paragraph that is too
//! long is cut at sentence ends; neighbouring chunks share their last sentence(s) so an answer that straddles a cut is still found. Plain
//! string work written here (no dependency): the input is a person's own text and nothing in this needs more than a page of code.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Its place in the document, from 0.
    pub position: usize,
    pub text: String,
    /// The page of the original it starts on, from 1, when the reader marked pages (`<!-- page N -->`).
    pub page: Option<u32>,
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

fn joined_length(units: &[(Option<u32>, &str)]) -> usize {
    units.iter().map(|(_, s)| s.chars().count()).sum::<usize>() + units.len().saturating_sub(1) * 2
}

/// A paragraph that opens with the reader's page marker: the page, and what follows it.
fn marked(paragraph: &str) -> Option<(u32, &str)> {
    let (number, rest) = paragraph.strip_prefix("<!-- page ")?.split_once(" -->")?;
    Some((number.parse().ok()?, rest.trim()))
}

fn chunk(position: usize, units: &[(Option<u32>, &str)]) -> Chunk {
    Chunk {
        position,
        page: units.first().and_then(|(page, _)| *page),
        text: units
            .iter()
            .map(|(_, s)| *s)
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

impl Chunker {
    /// The chunks of `text` (plain text or Markdown), in order. Empty text gives none.
    #[must_use]
    pub fn chunks(&self, text: &str) -> Vec<Chunk> {
        let max = self.max_chars.max(1);
        let mut page = None;
        let units = text
            .split("\n\n")
            .map(str::trim)
            .filter_map(|p| {
                let rest = match marked(p) {
                    Some((number, rest)) => {
                        page = Some(number);
                        rest
                    }
                    None => p,
                };
                (!rest.is_empty()).then_some((page, rest))
            })
            .flat_map(|(page, p)| {
                let parts = if p.chars().count() <= max {
                    vec![p]
                } else {
                    sentences(p)
                };
                parts.into_iter().map(move |part| (page, part))
            })
            .flat_map(|(page, unit)| bounded_segments(unit, max).map(move |s| (page, s)));

        let mut out: Vec<Chunk> = Vec::new();
        let mut current: Vec<(Option<u32>, &str)> = Vec::new();
        let mut length = 0;
        for unit in units {
            let n = unit.1.chars().count();
            if !current.is_empty() && length + 2 + n > max {
                out.push(chunk(out.len(), &current));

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
            out.push(chunk(out.len(), &current));
        }
        out
    }
}

#[cfg(test)]
mod pages {
    use super::Chunker;

    #[test]
    fn a_passage_says_the_page_it_starts_on_and_drops_the_marker() {
        let chunker = Chunker {
            max_chars: 20,
            overlap_units: 0,
        };
        let found = chunker
            .chunks("<!-- page 1 -->\n\nRoses are red.\n\n<!-- page 2 -->\nViolets are blue.");
        let found: Vec<_> = found.iter().map(|c| (c.page, c.text.as_str())).collect();
        assert_eq!(
            found,
            [(Some(1), "Roses are red."), (Some(2), "Violets are blue.")]
        );
        assert_eq!(chunker.chunks("No pages here.")[0].page, None);
    }
}
