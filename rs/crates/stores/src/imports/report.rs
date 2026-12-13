use serde::{Deserialize, Serialize};

/// How many files left out, and how many read in part, a job names; the counts are of all of them.
const MAX_NAMED: usize = 200;

/// A file that was not indexed, and why.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LeftOut {
    pub path: String,
    pub reason: String,
}

/// A file that was indexed without some of its pages.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Incomplete {
    pub path: String,
    pub unread_pages: Vec<u32>,
}

/// What a job has to say about files that did not go in whole.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub left_out: Vec<LeftOut>,
    pub left_out_total: u64,
    pub incomplete: Vec<Incomplete>,
    pub incomplete_total: u64,
}

impl Report {
    pub(super) fn add(&mut self, path: &str, outcome: &FileOutcome) {
        let unread = match outcome {
            FileOutcome::ImportAborted(_) => return,
            FileOutcome::LeftOut(reason) => {
                self.left_out_total += 1;
                if self.left_out.len() < MAX_NAMED {
                    self.left_out.push(LeftOut {
                        path: path.to_owned(),
                        reason: reason.clone(),
                    });
                    // Files end in any order; the report is read in the order of their names.
                    self.left_out.sort_by(|a, b| a.path.cmp(&b.path));
                }
                return;
            }
            FileOutcome::Indexed { unread } | FileOutcome::Unchanged { unread } => unread,
        };
        if !unread.is_empty() {
            self.incomplete_total += 1;
            if self.incomplete.len() < MAX_NAMED {
                self.incomplete.push(Incomplete {
                    path: path.to_owned(),
                    unread_pages: unread.clone(),
                });
                self.incomplete.sort_by(|a, b| a.path.cmp(&b.path));
            }
        }
    }
}

/// What became of one file. `unread` are the pages of it that could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileOutcome {
    Indexed {
        unread: Vec<u32>,
    },
    Unchanged {
        unread: Vec<u32>,
    },
    LeftOut(String),
    /// The import cannot go on: files that were not begun never will be. What was indexed stays.
    ImportAborted(String),
}
