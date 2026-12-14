use crate::git::ScopeSpec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub worktree: String,
    pub scope: ScopeSpec,
    pub base_oid: Option<String>,
    pub target_oid: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rename_sources: BTreeMap<String, String>,
    pub created_at: String,
    pub last_accessed_at: String,
}
