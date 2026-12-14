pub mod diff;
pub mod files;
pub mod repository;
pub mod scope;

pub use diff::{Blob, Hunk, HunkLine, LineKind, ParsedDiff};
pub use files::{ChangedFile, Status};
pub use repository::Repo;
pub use scope::{Scope, ScopeSpec, Target};
