mod common;

use common::{Fixture, stdout};
use margin::git::{Repo, Scope, ScopeSpec};
use margin::review::{self, Resolution, Store};
use std::sync::Arc;

fn open(fixture: &Fixture, expr: Option<&str>) -> (Repo, Store, String) {
    let repo = fixture.repo();
    let store = Store::new(&repo);
    let scope = Scope::resolve(&repo, &ScopeSpec::parse(expr).unwrap()).unwrap();
    let session = review::open_session(&store, &repo, &scope).unwrap();
    (repo, store, session.id)
}

#[test]
fn state_lives_in_git_metadata_and_survives_restarts() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    let comment = review::add_comment(&store, &session, "README.md", "Explain this", None).unwrap();
    assert_eq!(comment.id, "c_01");
    assert_eq!(store.state_path(), fixture.path(".git/margin/state.json"));
    assert!(fixture.path(".git/margin/state.lock").exists());

    let (_, reopened, same_session) = open(&fixture, None);
    assert_eq!(same_session, session);
    let state = reopened.load().unwrap();
    assert_eq!(state.comments.len(), 1);
    assert_eq!(state.comments[0].body, "Explain this");
    assert_eq!(state.active_session.as_deref(), Some(session.as_str()));
}

#[test]
fn reviewing_leaves_the_working_tree_and_git_state_untouched() {
    let fixture = Fixture::with_changes();
    let snapshot = |fixture: &Fixture| {
        (
            fixture.git(&[
                "status",
                "--porcelain=v2",
                "--branch",
                "--untracked-files=all",
            ]),
            fixture.read("src/cache.rs"),
            fixture.read("src/client.rs"),
            fixture.git(&["config", "--local", "--list"]),
            fixture.git(&["for-each-ref"]),
            std::fs::read_to_string(fixture.path(".git/info/exclude")).unwrap_or_default(),
        )
    };
    let before = snapshot(&fixture);
    let index_before = std::fs::read(fixture.path(".git/index")).unwrap();

    let mut app = fixture.app();
    common::press(&mut app, &["j"]);
    common::comment(&mut app, "A comment");
    common::press(&mut app, &["3", "x"]);
    app.save_ui();
    assert!(fixture.margin(&["comments", "--all"]).status.success());
    assert!(fixture.margin(&["reopen", "c_01"]).status.success());

    assert_eq!(snapshot(&fixture), before);
    assert_eq!(
        std::fs::read(fixture.path(".git/index")).unwrap(),
        index_before
    );
    assert!(!fixture.path(".margin").exists());
    assert!(!fixture.path(".gitignore").exists());
}

#[test]
fn different_scopes_keep_separate_sessions() {
    let fixture = Fixture::new();
    fixture.write("README.md", "second\n");
    fixture.commit("second");
    let (_, store, working) = open(&fixture, None);
    review::add_comment(&store, &working, "README.md", "working tree", None).unwrap();
    let (_, _, historical) = open(&fixture, Some("HEAD~1..HEAD"));
    assert_ne!(historical, working);
    review::add_comment(&store, &historical, "README.md", "historical", None).unwrap();

    let state = store.load().unwrap();
    assert_eq!(state.active_session.as_deref(), Some(historical.as_str()));
    let bodies = |session: &str| -> Vec<String> {
        review::session_comments(&state, session)
            .into_iter()
            .map(|c| c.body)
            .collect()
    };
    assert_eq!(bodies(&working), ["working tree"]);
    assert_eq!(bodies(&historical), ["historical"]);

    let (_, _, resumed) = open(&fixture, Some("HEAD~1..HEAD"));
    assert_eq!(resumed, historical);
    assert_eq!(store.load().unwrap().sessions.len(), 2);
}

#[test]
fn the_working_tree_session_survives_head_changes() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    review::add_comment(&store, &session, "README.md", "keep me", None).unwrap();
    fixture.write("README.md", "new commit\n");
    fixture.commit("move head");
    let (_, _, after) = open(&fixture, None);
    assert_eq!(after, session);
    let state = store.load().unwrap();
    assert_eq!(review::session_comments(&state, &session).len(), 1);
    assert_eq!(
        state.session(&session).unwrap().base_oid.as_deref(),
        Some(fixture.git(&["rev-parse", "HEAD"]).trim())
    );
}

#[test]
fn concurrent_writers_do_not_lose_updates() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    let store = Arc::new(store);
    let threads: Vec<_> = (0..8)
        .map(|worker| {
            let (store, session) = (store.clone(), session.clone());
            std::thread::spawn(move || {
                for n in 0..10 {
                    let body = format!("worker {worker} comment {n}");
                    let comment =
                        review::add_comment(&store, &session, "README.md", &body, None).unwrap();
                    if n % 2 == 0 {
                        review::set_resolution(&store, &[comment.id], Resolution::Resolved)
                            .unwrap();
                    } else {
                        review::edit_comment(
                            &store,
                            &comment.id,
                            &body,
                            &format!("{body} (edited)"),
                        )
                        .unwrap();
                    }
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let state = store.load().unwrap();
    assert_eq!(state.comments.len(), 80);
    let ids: std::collections::BTreeSet<&str> =
        state.comments.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), 80);
    assert_eq!(state.comments.iter().filter(|c| !c.is_open()).count(), 40);
    assert_eq!(
        state
            .comments
            .iter()
            .filter(|c| c.body.ends_with("(edited)"))
            .count(),
        40
    );
}

#[test]
fn concurrent_cli_processes_do_not_lose_updates() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    let ids: Vec<String> = (0..12)
        .map(|n| {
            review::add_comment(&store, &session, "README.md", &format!("comment {n}"), None)
                .unwrap()
                .id
        })
        .collect();
    let root = fixture.root.clone();
    let threads: Vec<_> = ids
        .iter()
        .cloned()
        .map(|id| {
            let root = root.clone();
            std::thread::spawn(move || common::margin_in(&root, &["resolve", &id]))
        })
        .collect();
    for thread in threads {
        assert!(thread.join().unwrap().status.success());
    }
    let state = store.load().unwrap();
    assert!(state.comments.iter().all(|c| !c.is_open()));
    assert_eq!(state.comments.len(), 12);
}

#[test]
fn malformed_state_is_reported_and_preserved() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    let garbage = "{ this is not json";
    std::fs::write(store.state_path(), garbage).unwrap();

    let err = store.load().unwrap_err();
    assert!(format!("{err:#}").contains("is malformed"));
    assert!(review::add_comment(&store, &session, "README.md", "lost?", None).is_err());
    assert_eq!(
        std::fs::read_to_string(store.state_path()).unwrap(),
        garbage
    );

    let output = fixture.margin(&["comments"]);
    assert!(!output.status.success());
    assert!(common::stderr(&output).contains("is malformed"));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        std::fs::read_to_string(store.state_path()).unwrap(),
        garbage
    );
}

#[test]
fn unsupported_schema_versions_are_not_overwritten() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    let text = std::fs::read_to_string(store.state_path())
        .unwrap()
        .replace("\"schemaVersion\": 1", "\"schemaVersion\": 99");
    std::fs::write(store.state_path(), &text).unwrap();
    let err = review::add_comment(&store, &session, "README.md", "x", None).unwrap_err();
    assert!(err.to_string().contains("storage schema version 99"));
    assert_eq!(std::fs::read_to_string(store.state_path()).unwrap(), text);
}

#[test]
fn leftover_temporary_files_are_not_authoritative() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    review::add_comment(&store, &session, "README.md", "real", None).unwrap();
    std::fs::write(store.dir().join("state.json.tmp-999"), "{ partial").unwrap();
    let state = store.load().unwrap();
    assert_eq!(state.comments.len(), 1);
    review::add_comment(&store, &session, "README.md", "second", None).unwrap();
    assert_eq!(store.load().unwrap().comments.len(), 2);
}

#[test]
fn missing_state_is_initialized_on_first_use() {
    let fixture = Fixture::new();
    let store = Store::new(&fixture.repo());
    assert!(!store.dir().exists());
    assert!(store.load().unwrap().comments.is_empty());
    assert!(!store.dir().exists());
    open(&fixture, None);
    assert!(store.state_path().exists());
}

#[test]
fn editing_keeps_identity_and_creation_time() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    let created = review::add_comment(&store, &session, "README.md", "first", None).unwrap();
    let old = "2001-01-01T00:00:00Z";
    store
        .update(|state| {
            state.comments[0].updated_at = old.into();
            Ok(())
        })
        .unwrap();
    let edited =
        review::edit_comment(&store, &created.id, &created.body, "second\nline — ünïcode").unwrap();
    assert_eq!(edited.id, created.id);
    assert_eq!(edited.created_at, created.created_at);
    assert_ne!(edited.updated_at, old);
    assert_eq!(edited.body, "second\nline — ünïcode");
    assert!(review::edit_comment(&store, &created.id, &created.body, "  \n ").is_err());
    assert!(review::add_comment(&store, &session, "README.md", "", None).is_err());
}

#[test]
fn deleting_and_resolving_are_explicit_and_idempotent() {
    let fixture = Fixture::new();
    let (_, store, session) = open(&fixture, None);
    let a = review::add_comment(&store, &session, "README.md", "a", None)
        .unwrap()
        .id;
    let b = review::add_comment(&store, &session, "README.md", "b", None)
        .unwrap()
        .id;

    let err = review::set_resolution(&store, &[a.clone(), "c_77".into()], Resolution::Resolved)
        .unwrap_err();
    assert_eq!(err.to_string(), "unknown comment id: c_77");
    assert!(store.load().unwrap().comments.iter().all(|c| c.is_open()));

    review::set_resolution(&store, std::slice::from_ref(&a), Resolution::Resolved).unwrap();
    let old = "2001-01-01T00:00:00Z";
    store
        .update(|state| {
            state.comments[0].updated_at = old.into();
            Ok(())
        })
        .unwrap();
    let second =
        review::set_resolution(&store, std::slice::from_ref(&a), Resolution::Resolved).unwrap();
    assert_eq!(old, second[0].updated_at);
    assert_eq!(store.load().unwrap().comments.len(), 2);

    review::delete_comment(&store, &b, "b").unwrap();
    assert!(review::delete_comment(&store, &b, "b").is_err());
    let state = store.load().unwrap();
    assert_eq!(state.comments.len(), 1);
    let next = review::add_comment(&store, &session, "README.md", "c", None).unwrap();
    assert_eq!(next.id, "c_03");
}

#[cfg(unix)]
#[test]
fn a_linked_state_directory_cannot_redirect_writes_into_source() {
    let fixture = Fixture::new();
    std::os::unix::fs::symlink(fixture.path("src"), fixture.path(".git/margin")).unwrap();
    let repo = fixture.repo();
    let store = Store::new(&repo);
    let scope = Scope::resolve(&repo, &ScopeSpec::WorkingTree).unwrap();
    assert!(review::open_session(&store, &repo, &scope).is_err());
    assert!(store.save_ui(&Default::default()).is_err());
    assert_eq!(fixture.git(&["status", "--porcelain"]), "");
}
