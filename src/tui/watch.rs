use crate::app::Msg;
use crate::git::Repo;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

#[derive(Debug, PartialEq, Eq)]
enum Change {
    Repo,
    State,
    Ignored,
}

fn git_metadata(relative: &Path) -> Change {
    let text = relative.to_string_lossy();
    if text == "margin/state.json" {
        Change::State
    } else if text.ends_with(".lock") {
        Change::Ignored
    } else if text == "HEAD"
        || text == "index"
        || text == "packed-refs"
        || text.starts_with("refs/")
    {
        Change::Repo
    } else {
        Change::Ignored
    }
}

/// Decides whether a changed path matters: working-tree files and the parts
/// of Git metadata that move HEAD, the index or refs trigger a refresh;
/// Margin's own state file triggers a comment reload; everything else inside
/// Git metadata is noise.
fn classify(path: &Path, git_dir: &Path, common_dir: &Path) -> Change {
    if let Ok(relative) = path.strip_prefix(git_dir) {
        git_metadata(relative)
    } else if let Ok(relative) = path.strip_prefix(common_dir) {
        git_metadata(relative)
    } else {
        Change::Repo
    }
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Watches the worktree and its Git metadata. The returned watcher must be
/// kept alive for as long as notifications are wanted.
pub fn start(repo: &Repo, tx: Sender<Msg>) -> notify::Result<RecommendedWatcher> {
    let root = real(&repo.root);
    let git_dir = real(&repo.git_dir);
    let common_dir = real(&repo.common_dir);
    let (git, common) = (git_dir.clone(), common_dir.clone());
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        let changes: Vec<Change> = event
            .paths
            .iter()
            .map(|path| classify(path, &git, &common))
            .collect();
        if changes.contains(&Change::State) {
            let _ = tx.send(Msg::StateChanged);
        }
        if changes.contains(&Change::Repo) {
            let _ = tx.send(Msg::RepoChanged);
        }
    })?;
    watcher.watch(&root, RecursiveMode::Recursive)?;
    if !git_dir.starts_with(&root) {
        watcher.watch(&git_dir, RecursiveMode::Recursive)?;
    }
    if !common_dir.starts_with(&root) && !common_dir.starts_with(&git_dir) && common_dir != git_dir
    {
        let _ = watcher.watch(&common_dir.join("refs"), RecursiveMode::Recursive);
    }
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_changed_paths() {
        let git = Path::new("/repo/.git");
        let check = |path: &str| classify(Path::new(path), git, git);
        assert_eq!(check("/repo/src/lib.rs"), Change::Repo);
        assert_eq!(check("/repo/.git/HEAD"), Change::Repo);
        assert_eq!(check("/repo/.git/index"), Change::Repo);
        assert_eq!(check("/repo/.git/refs/heads/main"), Change::Repo);
        assert_eq!(check("/repo/.git/index.lock"), Change::Ignored);
        assert_eq!(check("/repo/.git/objects/ab/cdef"), Change::Ignored);
        assert_eq!(check("/repo/.git/margin/state.json"), Change::State);
        assert_eq!(check("/repo/.git/margin/ui-state.json"), Change::Ignored);
        assert_eq!(
            check("/repo/.git/margin/state.json.tmp-42"),
            Change::Ignored
        );
    }
}
