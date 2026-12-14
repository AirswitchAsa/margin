mod common;

use common::{Fixture, git_in};
use margin::document::source::HighlightCache;
use margin::document::{self, FileEntry, RowKind};
use margin::git::files::{all_files, changed_files};
use margin::git::{ChangedFile, Repo, Scope, ScopeSpec, Status};
use std::collections::BTreeSet;

fn scope(fixture: &Fixture, expr: Option<&str>) -> Scope {
    Scope::resolve(&fixture.repo(), &ScopeSpec::parse(expr).unwrap()).unwrap()
}

fn changes(fixture: &Fixture, expr: Option<&str>) -> Vec<(String, Status)> {
    changed_files(&fixture.repo(), &scope(fixture, expr))
        .unwrap()
        .into_iter()
        .map(|f| (f.path, f.status))
        .collect()
}

fn entry(fixture: &Fixture, expr: Option<&str>, path: &str) -> (Scope, FileEntry) {
    let scope = scope(fixture, expr);
    let change: Option<ChangedFile> = changed_files(&fixture.repo(), &scope)
        .unwrap()
        .into_iter()
        .find(|f| f.path == path);
    (
        scope,
        FileEntry {
            path: path.to_owned(),
            change,
        },
    )
}

fn load(fixture: &Fixture, expr: Option<&str>, path: &str) -> document::FileData {
    let (scope, entry) = entry(fixture, expr, path);
    document::load(
        &fixture.repo(),
        &scope,
        &entry,
        3,
        &mut HighlightCache::default(),
    )
}

#[test]
fn discovers_the_root_from_nested_directories() {
    let fixture = Fixture::new();
    let repo = Repo::discover(&fixture.path("src")).unwrap();
    assert_eq!(repo.root, fixture.root);
    assert_eq!(repo.git_dir, fixture.root.join(".git"));
    assert_eq!(repo.name(), "project");
}

#[test]
fn rejects_directories_outside_a_repository() {
    let dir = tempfile::TempDir::new().unwrap();
    let err = Repo::discover(dir.path()).unwrap_err().to_string();
    assert!(err.contains("is not inside a Git worktree"), "{err}");
}

#[test]
fn linked_worktrees_have_their_own_metadata_directory() {
    let fixture = Fixture::new();
    let linked = fixture.root.parent().unwrap().join("linked");
    fixture.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "feature",
        linked.to_str().unwrap(),
    ]);
    let main = fixture.repo();
    let other = Repo::discover(&linked).unwrap();
    assert_eq!(other.root, linked);
    assert_ne!(other.git_dir, main.git_dir);
    assert!(other.git_dir.starts_with(main.git_dir.join("worktrees")));
    assert_eq!(other.common_dir, main.git_dir);
}

#[test]
fn working_tree_scope_covers_staged_unstaged_and_untracked_changes() {
    let fixture = Fixture::new();
    fixture.write("src/lib.rs", "staged\n");
    fixture.git(&["add", "src/lib.rs"]);
    fixture.write("README.md", "unstaged\n");
    fixture.write("notes.txt", "untracked\n");
    fixture.write("target/out.bin", "ignored\n");
    fixture.write(".gitignore", "target/\n");
    assert_eq!(
        changes(&fixture, None),
        [
            (".gitignore".to_owned(), Status::Untracked),
            ("README.md".to_owned(), Status::Modified),
            ("notes.txt".to_owned(), Status::Untracked),
            ("src/lib.rs".to_owned(), Status::Modified),
        ]
    );
    let all = all_files(&fixture.repo(), &scope(&fixture, None)).unwrap();
    assert!(all.contains(&"notes.txt".to_owned()));
    assert!(all.contains(&"src/cache.rs".to_owned()));
    assert!(!all.iter().any(|path| path.starts_with("target/")));
    assert_eq!(all.len(), all.iter().collect::<BTreeSet<_>>().len());
}

#[test]
fn renamed_and_deleted_files_are_reported() {
    let fixture = Fixture::new();
    fixture.git(&["mv", "src/cache.rs", "src/store.rs"]);
    fixture.remove("src/old.rs");
    let repo = fixture.repo();
    let files = changed_files(&repo, &scope(&fixture, None)).unwrap();
    let renamed = files.iter().find(|f| f.path == "src/store.rs").unwrap();
    assert_eq!(renamed.status, Status::Renamed);
    assert_eq!(renamed.old_path.as_deref(), Some("src/cache.rs"));
    let deleted = files.iter().find(|f| f.path == "src/old.rs").unwrap();
    assert_eq!(deleted.status, Status::Deleted);

    let data = load(&fixture, None, "src/old.rs");
    assert!(data.new.is_none());
    assert_eq!(data.old.as_ref().unwrap().lines, ["pub fn old() {}"]);
    let rows = document::diff_rows(&data, &BTreeSet::new(), true);
    assert_eq!(rows.last().unwrap().kind, RowKind::Deletion);
    assert_eq!(document::source_rows(&data)[0].old, Some(1));
}

#[test]
fn untracked_files_are_rendered_as_additions() {
    let fixture = Fixture::with_changes();
    let data = load(&fixture, None, "src/client.rs");
    assert_eq!(data.status, Some(Status::Untracked));
    let rows = document::diff_rows(&data, &BTreeSet::new(), true);
    assert_eq!(rows[0].kind, RowKind::HunkHeader);
    assert_eq!((rows[1].kind, rows[1].new), (RowKind::Addition, Some(1)));
    assert_eq!(rows[1].text, "pub fn connect() {}");
}

#[test]
fn diffs_are_parsed_against_both_snapshots() {
    let fixture = Fixture::with_changes();
    let data = load(&fixture, None, "src/cache.rs");
    let rows = document::diff_rows(&data, &BTreeSet::new(), true);
    let deletion = rows.iter().find(|r| r.kind == RowKind::Deletion).unwrap();
    assert_eq!(
        (deletion.old, deletion.text.trim()),
        (Some(5), "fetch(key)")
    );
    let additions: Vec<u32> = rows
        .iter()
        .filter(|r| r.kind == RowKind::Addition)
        .filter_map(|r| r.new)
        .collect();
    assert_eq!(additions, [5, 6]);
    assert!(!data.new.as_ref().unwrap().spans.is_empty());
    assert!(data.new.as_ref().unwrap().revision.is_none());
    assert!(data.old.as_ref().unwrap().revision.is_some());
}

#[test]
fn historical_scopes_use_the_selected_revisions() {
    let fixture = Fixture::new();
    fixture.git(&["checkout", "-q", "-b", "feature"]);
    fixture.write("src/feature.rs", "pub fn feature() {}\n");
    fixture.commit("feature");
    fixture.git(&["checkout", "-q", "main"]);
    fixture.write("README.md", "# Changed on main\n");
    fixture.commit("main moves on");
    fixture.write("uncommitted.txt", "not part of history\n");

    assert_eq!(
        changes(&fixture, Some("main...feature")),
        [("src/feature.rs".to_owned(), Status::Added)]
    );
    assert_eq!(
        changes(&fixture, Some("main..feature")),
        [
            ("README.md".to_owned(), Status::Modified),
            ("src/feature.rs".to_owned(), Status::Added)
        ]
    );
    assert_eq!(
        changes(&fixture, Some("HEAD~1..HEAD")),
        [("README.md".to_owned(), Status::Modified)]
    );
    let scope = scope(&fixture, Some("main...feature"));
    let all = all_files(&fixture.repo(), &scope).unwrap();
    assert!(all.contains(&"src/feature.rs".to_owned()));
    assert!(!all.contains(&"uncommitted.txt".to_owned()));

    let data = load(&fixture, Some("main..feature"), "README.md");
    assert_eq!(data.new.as_ref().unwrap().lines[0], "# Project");
    assert_eq!(data.old.as_ref().unwrap().lines[0], "# Changed on main");
    assert_eq!(
        data.new.as_ref().unwrap().revision.as_deref(),
        scope.target_oid()
    );
}

#[test]
fn invalid_revisions_are_reported() {
    let fixture = Fixture::new();
    let spec = ScopeSpec::parse(Some("nope..HEAD")).unwrap();
    let err = Scope::resolve(&fixture.repo(), &spec)
        .unwrap_err()
        .to_string();
    assert_eq!(err, "invalid revision 'nope'");
}

#[test]
fn repositories_without_commits_show_everything_as_added() {
    let fixture = Fixture::empty();
    fixture.write("a.txt", "one\n");
    fixture.write("b.txt", "two\n");
    fixture.git(&["add", "b.txt"]);
    let scope = scope(&fixture, None);
    assert!(scope.base_oid.is_none());
    assert_eq!(
        changes(&fixture, None),
        [
            ("a.txt".to_owned(), Status::Untracked),
            ("b.txt".to_owned(), Status::Added)
        ]
    );
    let data = load(&fixture, None, "b.txt");
    assert!(data.old.is_none());
    let rows = document::diff_rows(&data, &BTreeSet::new(), true);
    assert_eq!(
        (rows[1].kind, rows[1].text.as_str()),
        (RowKind::Addition, "two")
    );
}

#[test]
fn detached_head_is_supported() {
    let fixture = Fixture::new();
    fixture.write("README.md", "second\n");
    fixture.commit("second");
    fixture.git(&["checkout", "-q", "--detach", "HEAD~1"]);
    fixture.write("src/lib.rs", "changed while detached\n");
    assert_eq!(
        changes(&fixture, None),
        [("src/lib.rs".to_owned(), Status::Modified)]
    );
}

#[test]
fn filenames_with_spaces_and_unicode_round_trip() {
    let fixture = Fixture::new();
    let names = ["docs/my notes.md", "src/名前 α.rs", "we\"ird 'quotes'.txt"];
    for name in names {
        fixture.write(name, "first\n");
    }
    fixture.commit("odd names");
    for name in names {
        fixture.write(name, "first\nsecond\n");
    }
    let changed = changes(&fixture, None);
    for name in names {
        assert!(
            changed.contains(&(name.to_owned(), Status::Modified)),
            "{name}"
        );
        let data = load(&fixture, None, name);
        assert_eq!(data.hunks.len(), 1, "{name}");
        assert_eq!(data.new.as_ref().unwrap().lines, ["first", "second"]);
    }
    let all = all_files(&fixture.repo(), &scope(&fixture, None)).unwrap();
    assert!(names.iter().all(|name| all.contains(&name.to_string())));
}

#[test]
fn pathspec_characters_in_names_are_taken_literally() {
    let fixture = Fixture::new();
    fixture.write("src/[a].rs", "bracket\n");
    fixture.write("src/a.rs", "plain\n");
    fixture.commit("globs");
    fixture.write("src/[a].rs", "bracket changed\n");
    fixture.write("src/a.rs", "plain changed\n");
    let data = load(&fixture, None, "src/[a].rs");
    assert_eq!(data.hunks.len(), 1);
    assert_eq!(data.hunks[0].lines[1].text, "bracket changed");
}

#[test]
fn unsupported_content_gets_a_placeholder() {
    let fixture = Fixture::new();
    std::fs::write(fixture.path("image.bin"), [0u8, 159, 146, 150, 0, 1]).unwrap();
    std::fs::write(fixture.path("latin1.txt"), [b'c', b'a', b'f', 0xe9, b'\n']).unwrap();
    std::fs::write(fixture.path("huge.txt"), vec![b'x'; 5 * 1024 * 1024]).unwrap();
    let note = |path: &str| load(&fixture, None, path).note.unwrap_or_default();
    assert_eq!(note("image.bin"), "Binary file not shown");
    assert_eq!(note("latin1.txt"), "Unsupported text encoding (not UTF-8)");
    assert!(note("huge.txt").starts_with("File is too large to display"));

    let inner = fixture.root.parent().unwrap().join("inner");
    std::fs::create_dir(&inner).unwrap();
    git_in(&inner, &["init", "-q"]);
    git_in(&inner, &["commit", "-q", "--allow-empty", "-m", "inner"]);
    fixture.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        inner.to_str().unwrap(),
        "vendor/inner",
    ]);
    assert_eq!(
        note("vendor/inner"),
        "Directory or submodule; nothing to display"
    );
}

#[test]
fn external_diff_and_textconv_settings_are_ignored() {
    let fixture = Fixture::with_changes();
    fixture.git(&["config", "diff.external", "false"]);
    fixture.git(&["config", "core.pager", "false"]);
    let data = load(&fixture, None, "src/cache.rs");
    assert_eq!(data.hunks.len(), 1);
    assert!(data.note.is_none());
}
