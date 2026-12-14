pub mod anchor;
pub mod comment;
pub mod export;
pub mod session;
pub mod store;

pub use comment::{Anchor, AnchorStatus, Comment, LineRange, Original, Resolution, Side};
pub use session::Session;
pub use store::{State, Store, UiState};

use crate::git::{Blob, ChangedFile, Repo, Scope, Target, diff, files};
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
                if session.base_oid != scope.base_oid {
                    session.rename_sources.clear();
                }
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
                    rename_sources: Default::default(),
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
            original_file: None,
            first_anchor: None,
            created_at: now.clone(),
            updated_at: now,
        };
        state.comments.push(comment.clone());
        Ok(comment)
    })
}

pub fn edit_comment(store: &Store, id: &str, original: &str, body: &str) -> Result<Comment> {
    let body = clean_body(body)?;
    store.update(|state| {
        let comment = unchanged(state, id, original)?;
        if comment.body != body {
            comment.body = body;
            comment.updated_at = time::now();
        }
        Ok(comment.clone())
    })
}

pub fn reattach(
    store: &Store,
    previous: &Comment,
    path: &str,
    anchor: Option<Anchor>,
) -> Result<Comment> {
    store.update(|state| {
        let comment = unchanged(state, &previous.id, &previous.body)?;
        if comment.session_id != previous.session_id
            || comment.path != previous.path
            || comment.anchor != previous.anchor
        {
            bail!("{} moved elsewhere. Check its location first", previous.id);
        }
        if comment.anchor.is_some() != anchor.is_some() {
            bail!("Choose the same kind of target");
        }
        if comment.path == path && comment.anchor == anchor {
            return Ok(comment.clone());
        }
        if let Some(first) = comment.anchor.take() {
            comment.first_anchor.get_or_insert_with(|| Box::new(first));
        } else {
            comment
                .original_file
                .get_or_insert_with(|| comment.path.clone());
        }
        comment.path = path.to_owned();
        comment.anchor = anchor;
        comment.updated_at = time::now();
        Ok(comment.clone())
    })
}

pub fn delete_comment(store: &Store, id: &str, original: &str) -> Result<()> {
    store.update(|state| {
        unchanged(state, id, original)?;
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

fn unchanged<'a>(state: &'a mut State, id: &str, original: &str) -> Result<&'a mut Comment> {
    let comment = state
        .comments
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| anyhow!("{id} was deleted"))?;
    if comment.body != original {
        bail!("{id} changed elsewhere. Review the latest comment first");
    }
    Ok(comment)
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

fn target_path<'a>(
    repo: &Repo,
    scope: &Scope,
    session: &'a Session,
    comment: &'a Comment,
    changed: &'a [ChangedFile],
) -> &'a str {
    let path = comment.path.as_str();
    if comment.anchor.as_ref().is_some_and(|a| a.side == Side::Old) {
        return path;
    }
    let previous = session
        .rename_sources
        .get(path)
        .filter(|_| session.base_oid == scope.base_oid);
    if previous.is_none()
        && let Some(anchor) = &comment.anchor
    {
        // Older reviews only have the path saved in the range anchor.
        let original = &anchor.original.path;
        if original != path
            && !changed.iter().any(|f| f.path == path)
            && match &scope.target {
                Target::WorkingTree => repo
                    .root
                    .join(path)
                    .symlink_metadata()
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                Target::Commit(oid) => repo.blob_oid(oid, path).is_none(),
            }
            && let Some(base) = &scope.base_oid
            && repo.blob_oid(base, original).is_some()
        {
            return files::renamed_path(path, Some(original), changed);
        }
    }
    files::renamed_path(path, previous.map(String::as_str), changed)
}

/// Content hash and lines of one side of a file.
type Content = (String, Vec<String>);

pub fn sync_anchors(
    store: &Store,
    repo: &Repo,
    scope: &Scope,
    session_id: &str,
    changed: &[ChangedFile],
) -> Result<()> {
    let before = store.load()?;
    let Some(session) = before.session(session_id) else {
        bail!("unknown session '{session_id}'");
    };
    let rename_sources = changed
        .iter()
        .filter_map(|file| Some((file.path.clone(), file.old_path.clone()?)))
        .collect();
    let mut snapshots: HashMap<(Side, String), Option<Content>> = HashMap::new();
    let mut updates = HashMap::new();
    for comment in before
        .comments
        .iter()
        .filter(|c| c.session_id == session_id)
    {
        let side = comment.anchor.as_ref().map_or(Side::New, |a| a.side);
        let path = target_path(repo, scope, session, comment, changed);
        let located = comment.anchor.as_ref().map(|anchor| {
            let content = snapshots.entry((side, path.to_owned())).or_insert_with(|| {
                let bytes = side_bytes(repo, scope, side, path)?;
                let text = std::str::from_utf8(&bytes).ok()?;
                Some((anchor::content_hash(&bytes), anchor::split_lines(text)))
            });
            match content {
                Some((hash, lines)) => anchor::relocate(anchor, hash, lines),
                None => (AnchorStatus::Outdated, None),
            }
        });
        if comment.path != path || located != comment.anchor.as_ref().map(|a| (a.status, a.current))
        {
            updates.insert(comment.id.as_str(), (comment, path, located));
        }
    }
    if updates.is_empty()
        && session.rename_sources == rename_sources
        && session.base_oid == scope.base_oid
        && session.target_oid.as_deref() == scope.target_oid()
    {
        return Ok(());
    }
    store.update(|state| {
        let Some(current) = state.sessions.iter_mut().find(|s| s.id == session_id) else {
            bail!("unknown session '{session_id}'");
        };
        if current.base_oid != session.base_oid
            || current.target_oid != session.target_oid
            || current.rename_sources != session.rename_sources
        {
            return Ok(());
        }
        current.rename_sources = rename_sources;
        current.base_oid.clone_from(&scope.base_oid);
        current.target_oid = scope.target_oid().map(str::to_owned);
        for comment in state
            .comments
            .iter_mut()
            .filter(|c| c.session_id == session_id)
        {
            let Some((previous, path, located)) = updates.remove(comment.id.as_str()) else {
                continue;
            };
            if comment.path != previous.path || comment.anchor != previous.anchor {
                continue;
            }
            if comment.anchor.is_none() && comment.original_file.is_none() {
                comment.original_file = Some(comment.path.clone());
            }
            comment.path = path.to_owned();
            if let (Some(anchor), Some((status, current))) = (&mut comment.anchor, located) {
                anchor.status = status;
                anchor.current = current;
            }
        }
        Ok(())
    })
}
