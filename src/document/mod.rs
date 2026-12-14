pub mod highlight;
pub mod selection;
pub mod source;

use crate::git::{Hunk, LineKind, Status};
use crate::review::Side;
use std::ops::Range;
use std::sync::Arc;

pub use source::{FileEntry, diff_rows, load, source_rows};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Diff,
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Context,
    Addition,
    Deletion,
    HunkHeader,
    Fold {
        len: u32,
    },
    /// A review comment shown between code lines; `text` holds its id.
    Comment,
    /// The comment being written.
    Draft,
}

/// A logical position in source, independent of how rows are rendered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub side: Side,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
    /// Byte ranges of `text` that differ from the paired line.
    pub emphasis: Vec<Range<usize>>,
}

impl Row {
    pub fn is_source(&self) -> bool {
        matches!(
            self.kind,
            RowKind::Context | RowKind::Addition | RowKind::Deletion
        )
    }

    pub fn pos(&self) -> Option<Pos> {
        let (side, line) = match self.kind {
            RowKind::Deletion => (Side::Old, self.old?),
            RowKind::Context | RowKind::Addition => match self.new {
                Some(line) => (Side::New, line),
                None => (Side::Old, self.old?),
            },
            RowKind::HunkHeader | RowKind::Fold { .. } | RowKind::Comment | RowKind::Draft => {
                return None;
            }
        };
        Some(Pos { side, line })
    }

    pub fn line_on(&self, side: Side) -> Option<u32> {
        if !self.is_source() {
            return None;
        }
        match side {
            Side::New if self.kind != RowKind::Deletion => self.new,
            Side::Old if self.kind != RowKind::Addition => self.old,
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub slot: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub lines: Vec<String>,
    pub spans: Arc<Vec<Vec<Span>>>,
    pub hash: String,
    /// Commit the content was read from; `None` for the working tree.
    pub revision: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileData {
    pub path: String,
    pub old_path: Option<String>,
    pub status: Option<Status>,
    pub old: Option<Snapshot>,
    pub new: Option<Snapshot>,
    pub hunks: Vec<Hunk>,
    /// Shown instead of content: binary, oversized, undecodable, submodule.
    pub note: Option<String>,
}

impl FileData {
    pub fn snapshot(&self, side: Side) -> Option<&Snapshot> {
        match side {
            Side::Old => self.old.as_ref(),
            Side::New => self.new.as_ref(),
        }
    }

    /// The path a comment on `side` should be stored under.
    pub fn path_on(&self, side: Side) -> &str {
        match (side, &self.old_path) {
            (Side::Old, Some(old)) => old,
            _ => &self.path,
        }
    }

    pub fn has_diff(&self) -> bool {
        self.status.is_some()
    }

    /// Closest new-side line for an old-side line, following hunk offsets.
    pub fn old_to_new(&self, line: u32) -> u32 {
        let mut delta: i64 = 0;
        for hunk in &self.hunks {
            if line < hunk.old_start {
                break;
            }
            if line < hunk.old_start + hunk.old_len {
                let (mut old, mut new) = (hunk.old_start, hunk.new_start);
                let context = |kind| kind == LineKind::Context;
                for run in hunk
                    .lines
                    .chunk_by(|a, b| context(a.kind) == context(b.kind))
                {
                    let old_len =
                        run.iter().filter(|l| l.kind != LineKind::Addition).count() as u32;
                    let new_len =
                        run.iter().filter(|l| l.kind != LineKind::Deletion).count() as u32;
                    if line < old + old_len {
                        let nearest = new + (line - old).min(new_len.saturating_sub(1));
                        let last = self.new.as_ref().map_or(1, |s| s.lines.len() as u32);
                        return nearest.min(last).max(1);
                    }
                    old += old_len;
                    new += new_len;
                }
            }
            delta =
                i64::from(hunk.new_start + hunk.new_len) - i64::from(hunk.old_start + hunk.old_len);
        }
        (i64::from(line) + delta).max(1) as u32
    }
}
