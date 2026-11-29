//! Cutting a document into passages a question can be matched to. The cutting is the `text-splitter` library's: it keeps Markdown
//! structure (headings, paragraphs, code) together where it fits, and neighbouring chunks overlap so that an answer that straddles a cut is
//! still found. This only fixes the sizes we use and the shape we hand on.

use text_splitter::{ChunkConfig, MarkdownSplitter};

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
    /// How many characters a chunk repeats from the one before.
    pub overlap_chars: usize,
}

impl Default for Chunker {
    fn default() -> Self {
        Self {
            max_chars: 1200,
            overlap_chars: 150,
        }
    }
}

impl Chunker {
    /// The chunks of `text` (plain text or Markdown), in order. Empty text gives none.
    #[must_use]
    pub fn chunks(&self, text: &str) -> Vec<Chunk> {
        let overlap = self.overlap_chars.min(self.max_chars.saturating_sub(1));
        let config = ChunkConfig::new(self.max_chars)
            .with_overlap(overlap)
            .unwrap_or_else(|_| ChunkConfig::new(self.max_chars));
        MarkdownSplitter::new(config)
            .chunks(text)
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .enumerate()
            .map(|(position, c)| Chunk {
                position,
                text: c.to_owned(),
            })
            .collect()
    }
}
