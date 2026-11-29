//! Finding the right passages of a knowledge base: cutting text into chunks (`text-splitter`), scoring a question against them two ways, by
//! the words (`bm25`) and by the meaning (vectors), and fusing the two rankings. Pure: no database, no web, no vendor. The vendor that turns
//! text into vectors is the `Embedder` contract; where chunks are kept is the stores' business.

pub mod bm25;
pub mod chunk;
pub mod embed;
pub mod fuse;
pub mod vector;

pub use bm25::Keywords;
pub use chunk::{Chunk, Chunker};
pub use embed::{EmbedError, Embedder};
pub use fuse::reciprocal_rank_fusion;
pub use vector::{best_by_meaning, cosine, normalize};
