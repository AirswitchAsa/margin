pub mod anchor;
pub mod comment;
pub mod export;
pub mod session;
pub mod store;

pub use comment::{Anchor, AnchorStatus, Comment, LineRange, Original, Resolution, Side};
pub use session::Session;
pub use store::{State, Store, UiState};

use crate::git::{Blob, ChangedFile, Repo, Scope, ScopeSpec, Target, diff};
use crate::time;
use anyhow::{Result, anyhow, bail};
use std::collections::HashMap;

pub fn open_session(store: &Store, repo: &Repo, scope: &Scope) -> Result<Session> {
    store.update(|state| {
        let now = time::now();
        let existing = state.sessions.iter_mut().find(|s| s.scope == scope.spec);
        let session = match existing {
            Some(session) => {
                session.last_accessed_at = now;
                session.base_oid = scope.base_oid.clone();
                session.target_oid = scope.target_oid().map(str::to_owned);
                session.clone()
            }
            None => {
                state.next_session += 1;
                let session = Session {
                    id: format!("s_{:02}", state.next_session),
                    worktree: repo.root.display().to_string(),
                    scope: scope.spec.clone(),
                    base_oid: scope.base_oid.clone(),
                    target_oid: scope.target_oid().map(str::to_owned),
                    created_at: now.clone(),
                    last_accessed_at: now,
                };
                state.sessions.push(session.clone());
                session
            }
        };
        state.active_session = Some(session.id.clone());
        Ok(session)
    })
}

pub fn add_comment(
    store: &Store,
    session_id: &str,
    path: &str,
    body: &str,
    anchor: Option<Anchor>,
) -> Result<Comment> {
    let body = clean_body(body)?;
    store.update(|state| {
        if !state.sessions.iter().any(|s| s.id == session_id) {
            bail!("unknown session '{session_id}'");
        }
        state.next_comment += 1;
        let now = time::now();
        let comment = Comment {
            id: format!("c_{:02}", state.next_comment),
            session_id: session_id.to_owned(),
            path: path.to_owned(),
            body,
            status: Resolution::Open,
            anchor,
            created_at: now.clone(),
            updated_at: now,
        };
        state.comments.push(comment.clone());
        Ok(comment)
    })
}

pub fn edit_comment(store: &Store, id: &str, body: &str) -> Result<Comment> {
    let body = clean_body(body)?;
    store.update(|state| {
        let comment = find_mut(state, id)?;
        if comment.body != body {
            comment.body = body;
            comment.updated_at = time::now();
        }
        Ok(comment.clone())
    })
}

pub fn delete_comment(store: &Store, id: &str) -> Result<()> {
    store.update(|state| {
        find_mut(state, id)?;
        state.comments.retain(|c| c.id != id);
        Ok(())
    })
}

/// Validates every identifier before mutating anything; already-matching
/// comments are left untouched so the operation is idempotent.
pub fn set_resolution(store: &Store, ids: &[String], status: Resolution) -> Result<Vec<Comment>> {
    store.update(|state| {
        let unknown: Vec<&str> = ids
            .iter()
            .filter(|id| !state.comments.iter().any(|c| &c.id == *id))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            bail!("unknown comment id: {}", unknown.join(", "));
        }
        let mut changed = Vec::new();
        for comment in state.comments.iter_mut().filter(|c| ids.contains(&c.id)) {
            if comment.status != status {
                comment.status = status;
                comment.updated_at = time::now();
            }
            changed.push(comment.clone());
        }
        Ok(changed)
    })
}

fn clean_body(body: &str) -> Result<String> {
    let body = body.trim_end().replace("\r\n", "\n");
    if body.trim().is_empty() {
        bail!("empty comments are not allowed");
    }
    Ok(body)
}

fn find_mut<'a>(state: &'a mut State, id: &str) -> Result<&'a mut Comment> {
    state
        .comments
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| anyhow!("unknown comment id: {id}"))
}

pub fn session_comments(state: &State, session_id: &str) -> Vec<Comment> {
    let mut comments: Vec<Comment> = state
        .comments
        .iter()
        .filter(|c| c.session_id == session_id)
        .cloned()
        .collect();
    comments.sort_by(|a, b| {
        (&a.path, a.position(), &a.created_at, &a.id).cmp(&(
            &b.path,
            b.position(),
            &b.created_at,
            &b.id,
        ))
    });
    comments
}

/// Raw bytes of one side of the review for `path`, or `None` when that side
/// has no readable file there.
pub fn side_bytes(repo: &Repo, scope: &Scope, side: Side, path: &str) -> Option<Vec<u8>> {
    let blob = match (side, &scope.target) {
        (Side::New, Target::WorkingTree) => diff::read_worktree(repo, path),
        (Side::New, Target::Commit(oid)) => diff::read_revision(repo, oid, path),
        (Side::Old, _) => diff::read_revision(repo, scope.base_oid.as_deref()?, path),
    };
    match blob {
        Blob::Bytes(bytes) => Some(bytes),
        _ => None,
    }
}

/// Content hash and lines of one side of a file.
type Content = (String, Vec<String>);
type Located = (AnchorStatus, Option<LineRange>);

/// Re-evaluates every anchor of the session against current content and
/// persists whatever changed. Resolution status is never touched.
pub fn sync_anchors(
    store: &Store,
    repo: &Repo,
    scope: &Scope,
    session_id: &str,
    changed: &[ChangedFile],
) -> Result<bool> {
    let state = store.load()?;
    let mut snapshots: HashMap<(Side, String), Option<Content>> = HashMap::new();
    let mut snapshot = |side: Side, path: &str| {
        snapshots
            .entry((side, path.to_owned()))
            .or_insert_with(|| {
                let bytes = side_bytes(repo, scope, side, path)?;
                let text = String::from_utf8(bytes.clone()).ok()?;
                Some((anchor::content_hash(&bytes), anchor::split_lines(&text)))
            })
            .clone()
    };
    let mut updates: Vec<(String, String, Option<Located>)> = Vec::new();
    for comment in state.comments.iter().filter(|c| c.session_id == session_id) {
        let side = comment.anchor.as_ref().map_or(Side::New, |a| a.side);
        let mut path = comment.path.clone();
        let mut content = snapshot(side, &path);
        if content.is_none() && side == Side::New {
            let renamed = changed
                .iter()
                .find(|f| f.old_path.as_deref() == Some(path.as_str()));
            if let Some(file) = renamed {
                path = file.path.clone();
                content = snapshot(side, &path);
            }
        }
        let located = comment.anchor.as_ref().map(|a| match &content {
            Some((hash, lines)) => anchor::relocate(a, hash, lines),
            None => (AnchorStatus::Outdated, None),
        });
        let anchor_changed = match (&comment.anchor, &located) {
            (Some(a), Some((status, current))) => a.status != *status || a.current != *current,
            _ => false,
        };
        if anchor_changed || path != comment.path {
            updates.push((comment.id.clone(), path, located));
        }
    }
    if updates.is_empty() {
        return Ok(false);
    }
    store.update(|state| {
        for (id, path, located) in &updates {
            let Some(comment) = state.comments.iter_mut().find(|c| &c.id == id) else {
                continue;
            };
            comment.path = path.clone();
            if let (Some(anchor), Some((status, current))) = (&mut comment.anchor, located) {
                anchor.status = *status;
                anchor.current = *current;
            }
        }
        Ok(())
    })?;
    Ok(true)
}

/// Resolves the scope a stored session was created with, for agent-facing
/// commands that need current source content.
pub fn session_scope(repo: &Repo, spec: &ScopeSpec) -> Result<Scope> {
    Scope::resolve(repo, spec)
}
