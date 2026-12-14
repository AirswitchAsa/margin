mod common;

use common::{Fixture, comment, margin_in, press, stderr, stdout};
use serde_json::Value;

/// A working tree with three comments: a line, a range and a file comment.
fn reviewed() -> Fixture {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "Can we avoid the fallback?");
    press(&mut app, &["d", "j"]);
    comment(&mut app, "Explain this chain.\nIt is hard to follow.");
    press(&mut app, &["shift+f"]);
    common::type_text(&mut app, "File-level thought");
    press(&mut app, &["ctrl+s"]);
    assert_eq!(app.comments.len(), 3);
    fixture
}

fn json(fixture: &Fixture, args: &[&str]) -> Value {
    let output = fixture.margin(args);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    serde_json::from_str(&stdout(&output)).expect("valid JSON")
}

#[test]
fn comments_are_exported_as_markdown_by_default() {
    let fixture = reviewed();
    let output = fixture.margin(&["comments"]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.starts_with("# Margin Review Feedback\n"));
    assert!(text.contains(&format!("Repository: {}\n", fixture.root.display())));
    assert!(text.contains("Session: s_01\nScope: HEAD → working tree\nOpen comments: 3\n"));
    assert!(
        text.contains(
            "## [c_03] src/cache.rs\n\nStatus: open\nAnchor: none (file-level comment)\n"
        )
    );
    assert!(text.contains("## [c_01] src/cache.rs:5\n\nStatus: open\nAnchor: exact\nSide: new\n"));
    assert!(text.contains("Selected code:\n\n            self.lookup(key)\n"));
    assert!(text.contains("## [c_02] src/cache.rs:5–6\n"));
    assert!(text.contains("> Explain this chain.\n> It is hard to follow.\n"));
    assert!(!text.contains('\x1b'));
}

#[test]
fn json_export_is_parseable_and_versioned() {
    let fixture = reviewed();
    fixture.commit("advance HEAD after the review");
    let value = json(&fixture, &["comments", "--format", "json"]);
    assert_eq!(value["schemaVersion"], 1);
    assert_eq!(
        value["repository"]["root"],
        fixture.root.display().to_string()
    );
    assert_eq!(value["session"]["id"], "s_01");
    assert_eq!(value["session"]["scope"]["kind"], "working-tree");
    assert_eq!(value["session"]["scope"]["base"], "HEAD");
    assert_eq!(
        value["session"]["scope"]["baseOid"],
        fixture.git(&["rev-parse", "HEAD"]).trim()
    );
    let comments = value["comments"].as_array().unwrap();
    assert_eq!(comments.len(), 3);
    let range = comments.iter().find(|c| c["id"] == "c_02").unwrap();
    assert_eq!(range["path"], "src/cache.rs");
    assert_eq!(range["kind"], "range");
    assert_eq!(range["status"], "open");
    assert_eq!(range["anchor"]["side"], "new");
    assert_eq!(range["anchor"]["status"], "exact");
    assert_eq!(range["anchor"]["original"]["startLine"], 5);
    assert_eq!(range["anchor"]["current"]["endLine"], 6);
    assert!(
        range["anchor"]["original"]["contentHash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(
        range["anchor"]["contextBefore"].as_array().unwrap().len(),
        3
    );
    let created = range["createdAt"].as_str().unwrap();
    assert!(created.len() == 20 && created.ends_with('Z') && created.contains('T'));
    let file = comments.iter().find(|c| c["id"] == "c_03").unwrap();
    assert_eq!(file["kind"], "file");
    assert!(file["anchor"].is_null());
}

#[test]
fn resolve_and_reopen_are_idempotent_and_validated() {
    let fixture = reviewed();
    let output = fixture.margin(&["resolve", "c_01", "c_02"]);
    assert!(output.status.success());
    assert_eq!(stdout(&output), "c_01 resolved\nc_02 resolved\n");
    assert!(fixture.margin(&["resolve", "c_01"]).status.success());

    let open = json(&fixture, &["comments", "--format", "json"]);
    assert_eq!(open["comments"].as_array().unwrap().len(), 1);
    let all = json(&fixture, &["comments", "--format", "json", "--all"]);
    assert_eq!(all["comments"].as_array().unwrap().len(), 3);
    let markdown = stdout(&fixture.margin(&["comments", "--all"]));
    assert!(markdown.contains("Open comments: 1\nResolved comments: 2\n"));
    assert!(markdown.contains("Status: resolved"));

    let bad = fixture.margin(&["reopen", "c_01", "c_404"]);
    assert_eq!(bad.status.code(), Some(1));
    assert_eq!(stdout(&bad), "");
    assert!(stderr(&bad).contains("unknown comment id: c_404"));
    let still = json(&fixture, &["comments", "--format", "json"]);
    assert_eq!(still["comments"].as_array().unwrap().len(), 1);

    assert_eq!(stdout(&fixture.margin(&["reopen", "c_01"])), "c_01 open\n");
    assert_eq!(stdout(&fixture.margin(&["reopen", "c_01"])), "c_01 open\n");
    let reopened = json(&fixture, &["comments", "--format", "json"]);
    assert_eq!(reopened["comments"].as_array().unwrap().len(), 2);
    assert!(!fixture.margin(&["resolve"]).status.success());
}

#[test]
fn exports_reflect_source_changes_made_after_the_review() {
    let fixture = reviewed();
    let current = fixture.read("src/cache.rs");
    fixture.write("src/cache.rs", &format!("// header\n{current}"));
    let moved = json(&fixture, &["comments", "--format", "json"]);
    let first = moved["comments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "c_01")
        .unwrap();
    assert_eq!(first["anchor"]["status"], "relocated");
    assert_eq!(first["anchor"]["current"]["startLine"], 6);
    assert_eq!(first["anchor"]["original"]["startLine"], 5);

    fixture.write("src/cache.rs", "pub struct Cache;\n");
    let text = stdout(&fixture.margin(&["comments"]));
    assert!(text.contains("Open comments: 3\n"));
    assert!(text.contains("## [c_01] src/cache.rs:5\n\nStatus: open\nAnchor: outdated\nSide: new\nOriginal source position: 5\n\nOriginal selected code:\n\n            self.lookup(key)\n"));
    let outdated = json(&fixture, &["comments", "--format", "json"]);
    let first = outdated["comments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "c_01")
        .unwrap();
    assert_eq!(first["anchor"]["status"], "outdated");
    assert!(first["anchor"]["current"].is_null());

    let status = json(&fixture, &["status", "--format", "json"]);
    assert_eq!(status["counts"]["open"], 3);
    assert_eq!(status["counts"]["outdated"], 2);
    assert_eq!(status["counts"]["resolved"], 0);
}

#[test]
fn comments_can_be_filtered_by_file_and_session() {
    let fixture = reviewed();
    let mut app = fixture.app();
    press(&mut app, &["1", "tab"]);
    app.open_path("README.md", None, None);
    press(&mut app, &["2"]);
    comment(&mut app, "Readme note");

    let readme = json(
        &fixture,
        &["comments", "--format", "json", "--file", "./README.md"],
    );
    assert_eq!(readme["comments"].as_array().unwrap().len(), 1);
    assert_eq!(readme["comments"][0]["body"], "Readme note");
    let none = fixture.margin(&["comments", "--file", "src/lib.rs"]);
    assert!(none.status.success());
    assert!(stdout(&none).contains("Open comments: 0\n\nNo comments.\n"));

    let by_session = json(
        &fixture,
        &["comments", "--format", "json", "--session", "s_01"],
    );
    assert_eq!(by_session["comments"].as_array().unwrap().len(), 4);
    let unknown = fixture.margin(&["comments", "--session", "s_99"]);
    assert!(!unknown.status.success());
    assert!(stderr(&unknown).contains("unknown session 's_99'"));
}

#[test]
fn status_and_sessions_describe_the_review() {
    let fixture = reviewed();
    fixture.margin(&["resolve", "c_03"]);
    let text = stdout(&fixture.margin(&["status"]));
    assert_eq!(
        text,
        format!(
            "Repository: {}\nSession: s_01\nScope: HEAD → working tree\nOpen comments: 2\nResolved comments: 1\nOutdated comments: 0\n",
            fixture.root.display()
        )
    );
    fixture.commit("everything");
    drop(fixture.app_with(Default::default(), Some("HEAD~1..HEAD"), false));

    let sessions = json(&fixture, &["sessions", "--format", "json"]);
    assert_eq!(sessions["activeSession"], "s_02");
    let list = sessions["sessions"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["active"], false);
    assert_eq!(list[0]["counts"]["open"], 2);
    assert_eq!(list[1]["scope"]["kind"], "range");
    assert_eq!(list[1]["scope"]["base"], "HEAD~1");
    assert_eq!(list[1]["scope"]["target"], "HEAD");
    let text = stdout(&fixture.margin(&["sessions"]));
    assert!(text.contains("  s_01  HEAD → working tree  open 2  resolved 1"));
    assert!(text.contains("* s_02  HEAD~1..HEAD  open 0"));

    let active = json(&fixture, &["status", "--format", "json"]);
    assert_eq!(active["session"]["id"], "s_02");
    assert_eq!(active["counts"]["open"], 0);
}

#[test]
fn commands_work_from_subdirectories_without_a_session_or_tty() {
    let fixture = Fixture::new();
    let nested = fixture.path("src");
    let output = margin_in(&nested, &["comments"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("Session: none\nOpen comments: 0\n\nNo comments.\n"));
    let value: Value = serde_json::from_str(&stdout(&margin_in(
        &nested,
        &["comments", "--format", "json"],
    )))
    .unwrap();
    assert!(value["session"].is_null());
    assert_eq!(value["comments"].as_array().unwrap().len(), 0);
    assert_eq!(
        value["repository"]["root"],
        fixture.root.display().to_string()
    );
    assert!(stdout(&margin_in(&nested, &["sessions"])).contains("No review sessions."));
    assert!(!fixture.path(".git/margin").exists());
}

#[test]
fn failures_are_reported_on_stderr_with_a_nonzero_exit() {
    let outside = tempfile::TempDir::new().unwrap();
    let output = margin_in(outside.path(), &["status"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("is not inside a Git worktree"));

    let fixture = Fixture::new();
    let no_tty = fixture.margin(&[]);
    assert_eq!(no_tty.status.code(), Some(1));
    assert!(stderr(&no_tty).contains("needs an interactive terminal"));
    let bad_scope = fixture.margin(&["nope..HEAD"]);
    assert!(stderr(&bad_scope).contains("invalid revision 'nope'"));
    let bad_format = fixture.margin(&["comments", "--format", "yaml"]);
    assert_eq!(bad_format.status.code(), Some(2));

    let help = stdout(&fixture.margin(&["--help"]));
    assert!(help.contains("List all files and open the File view"));
    assert_eq!(
        stdout(&fixture.margin(&["--version"])).trim(),
        concat!("margin ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn invalid_configuration_is_diagnosed_before_starting() {
    let fixture = Fixture::new();
    let config_home = fixture.root.parent().unwrap().join("config");
    std::fs::create_dir_all(config_home.join("margin")).unwrap();
    std::fs::write(config_home.join("margin/config.toml"), "[ui]\ntheme = 12\n").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_margin"))
        .current_dir(&fixture.root)
        .env("XDG_CONFIG_HOME", &config_home)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("invalid configuration in"), "{message}");
    assert!(message.contains("config.toml"), "{message}");
}

#[test]
fn linked_worktrees_keep_independent_review_state() {
    let fixture = reviewed();
    let linked = fixture.root.parent().unwrap().join("linked");
    fixture.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "feature",
        linked.to_str().unwrap(),
    ]);
    let other = margin_in(&linked, &["status"]);
    assert!(stdout(&other).contains("Session: none\nOpen comments: 0\n"));
    assert!(stdout(&fixture.margin(&["status"])).contains("Open comments: 3\n"));

    std::fs::write(linked.join("README.md"), "changed in the linked worktree\n").unwrap();
    let repo = margin::git::Repo::discover(&linked).unwrap();
    let store = margin::review::Store::new(&repo);
    let scope = margin::git::Scope::resolve(&repo, &margin::git::ScopeSpec::WorkingTree).unwrap();
    let session = margin::review::open_session(&store, &repo, &scope).unwrap();
    margin::review::add_comment(&store, &session.id, "README.md", "linked only", None).unwrap();

    let linked_comments: Value = serde_json::from_str(&stdout(&margin_in(
        &linked,
        &["comments", "--format", "json"],
    )))
    .unwrap();
    assert_eq!(linked_comments["comments"].as_array().unwrap().len(), 1);
    assert_eq!(
        linked_comments["repository"]["root"],
        linked.display().to_string()
    );
    assert!(stdout(&fixture.margin(&["status"])).contains("Open comments: 3\n"));
    assert!(repo.git_dir.join("margin/state.json").exists());
    assert!(!linked.join(".margin").exists());
}
