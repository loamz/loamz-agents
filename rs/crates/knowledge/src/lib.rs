//! Finding the right passages of a knowledge base: cutting text into chunks, scoring a question against them two ways, by the words (BM25)
//! and by the meaning (vectors), and fusing the two rankings. The search itself is a contract (`PassageIndex`) with one adapter per engine. Pure: no database, no web, no vendor. The vendor that turns
//! text into vectors is the `Embedder` contract; where chunks are kept is the stores' business.

pub mod bm25;
pub mod chunk;
pub mod embed;
pub mod fuse;
pub mod index;
pub mod read;
pub mod vector;

pub use bm25::{Bm25, Statistics};
pub use chunk::{Chunk, Chunker};
pub use embed::{EmbedError, Embedder};
pub use fuse::reciprocal_rank_fusion;
pub use index::{Hit, InMemory, IndexError, Passage, PassageIndex, hybrid};
pub use read::{DocumentReader, PlainText, ReadError, Readers, Text, extension};
pub use vector::{Nearest, cosine, normalize};
