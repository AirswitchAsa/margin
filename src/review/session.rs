use crate::git::ScopeSpec;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub worktree: String,
    pub scope: ScopeSpec,
    pub base_oid: Option<String>,
    pub target_oid: Option<String>,
    pub created_at: String,
    pub last_accessed_at: String,
}
