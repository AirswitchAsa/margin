mod common;

use common::Fixture;
use margin::git::files::changed_files;
use margin::git::{Scope, ScopeSpec};
use margin::review::anchor::{self, NewAnchor};
use margin::review::{self, AnchorStatus, Comment, LineRange, Resolution, Side, Store};

struct Review<'a> {
    fixture: &'a Fixture,
    store: Store,
    session: String,
    spec: ScopeSpec,
}

impl<'a> Review<'a> {
    fn open(fixture: &'a Fixture, expr: Option<&str>) -> Review<'a> {
        let repo = fixture.repo();
        let store = Store::new(&repo);
        let spec = ScopeSpec::parse(expr).unwrap();
        let scope = Scope::resolve(&repo, &spec).unwrap();
        let session = review::open_session(&store, &repo, &scope).unwrap().id;
        Review {
            fixture,
            store,
            session,
            spec,
        }
    }

    fn scope(&self) -> Scope {
        Scope::resolve(&self.fixture.repo(), &self.spec).unwrap()
    }

    fn comment(&self, side: Side, path: &str, start: u32, end: u32) -> Comment {
        let repo = self.fixture.repo();
        let bytes = review::side_bytes(&repo, &self.scope(), side, path).expect("content");
        let lines = anchor::split_lines(&String::from_utf8(bytes.clone()).unwrap());
        let anchor = anchor::create(NewAnchor {
            side,
            path,
            lines: &lines,
            content_hash: &anchor::content_hash(&bytes),
            range: LineRange::new(start, end),
            revision: None,
            blob_oid: None,
        });
        review::add_comment(&self.store, &self.session, path, "feedback", Some(anchor)).unwrap()
    }

    fn sync(&self) -> Comment {
        let repo = self.fixture.repo();
        let scope = self.scope();
        let changed = changed_files(&repo, &scope).unwrap();
        review::sync_anchors(&self.store, &repo, &scope, &self.session, &changed).unwrap();
        self.store.load().unwrap().comments.remove(0)
    }
}

fn status(comment: &Comment) -> (AnchorStatus, Option<LineRange>) {
    let anchor = comment.anchor.as_ref().unwrap();
    (anchor.status, anchor.current)
}

#[test]
fn anchors_follow_code_through_edits() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    let created = review.comment(Side::New, "src/cache.rs", 4, 6);
    assert_eq!(
        created.anchor.as_ref().unwrap().selected_text,
        "    pub fn get(&self, key: u32) -> u32 {\n        fetch(key)\n    }"
    );
    assert_eq!(
        status(&review.sync()),
        (AnchorStatus::Exact, Some(LineRange::new(4, 6)))
    );

    let original = fixture.read("src/cache.rs");
    fixture.write("src/cache.rs", &format!("// one\n// two\n{original}"));
    let moved = review.sync();
    assert_eq!(
        status(&moved),
        (AnchorStatus::Relocated, Some(LineRange::new(6, 8)))
    );
    let anchor = moved.anchor.as_ref().unwrap();
    assert_eq!(anchor.original.range(), LineRange::new(4, 6));
    assert_eq!(
        anchor.selected_text,
        created.anchor.as_ref().unwrap().selected_text
    );

    fixture.write(
        "src/cache.rs",
        &original.replace("fetch(key)\n    }", "todo!()\n    }"),
    );
    let outdated = review.sync();
    assert_eq!(status(&outdated), (AnchorStatus::Outdated, None));
    assert_eq!(outdated.status, Resolution::Open);
    assert_eq!(
        outdated.anchor.as_ref().unwrap().original.range(),
        LineRange::new(4, 6)
    );

    fixture.write("src/cache.rs", &original);
    assert_eq!(
        status(&review.sync()),
        (AnchorStatus::Exact, Some(LineRange::new(4, 6)))
    );
}

#[test]
fn deleting_the_file_marks_comments_outdated_without_removing_them() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    review.comment(Side::New, "src/cache.rs", 1, 1);
    fixture.remove("src/cache.rs");
    let comment = review.sync();
    assert_eq!(status(&comment), (AnchorStatus::Outdated, None));
    assert!(comment.is_open());
    assert_eq!(comment.path, "src/cache.rs");
}

#[test]
fn resolution_is_independent_of_anchor_state() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    let comment = review.comment(Side::New, "src/cache.rs", 5, 5);
    review::set_resolution(&review.store, &[comment.id], Resolution::Resolved).unwrap();
    fixture.write("src/cache.rs", "entirely different\n");
    let synced = review.sync();
    assert_eq!(synced.status, Resolution::Resolved);
    assert_eq!(status(&synced).0, AnchorStatus::Outdated);
}

#[test]
fn comments_follow_renames_reported_by_git() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    review.comment(Side::New, "src/cache.rs", 9, 11);
    let file_level = review::add_comment(
        &review.store,
        &review.session,
        "src/cache.rs",
        "whole file",
        None,
    )
    .unwrap();
    fixture.git(&["mv", "src/cache.rs", "src/store.rs"]);
    let renamed = review.sync();
    assert_eq!(renamed.path, "src/store.rs");
    assert_eq!(
        renamed.anchor.as_ref().unwrap().original.path,
        "src/cache.rs"
    );
    assert_eq!(status(&renamed).0, AnchorStatus::Exact);
    let state = review.store.load().unwrap();
    let file_level = state
        .comments
        .iter()
        .find(|c| c.id == file_level.id)
        .unwrap();
    assert_eq!(file_level.path, "src/store.rs");
    fixture.git(&["mv", "src/store.rs", "src/storage.rs"]);
    assert_eq!(review.sync().path, "src/storage.rs");
    fixture.git(&["mv", "src/storage.rs", "src/cache.rs"]);
    assert_eq!(review.sync().path, "src/cache.rs");
}

#[test]
fn old_side_anchors_track_the_base_revision() {
    let fixture = Fixture::with_changes();
    let review = Review::open(&fixture, None);
    let comment = review.comment(Side::Old, "src/cache.rs", 5, 5);
    assert_eq!(
        comment.anchor.as_ref().unwrap().selected_text,
        "        fetch(key)"
    );
    fixture.write("src/cache.rs", "working tree rewritten\n");
    assert_eq!(
        status(&review.sync()),
        (AnchorStatus::Exact, Some(LineRange::new(5, 5)))
    );
    fixture.commit("rewrite");
    assert_eq!(status(&review.sync()), (AnchorStatus::Outdated, None));
}

#[test]
fn historical_scopes_anchor_to_committed_content() {
    let fixture = Fixture::new();
    fixture.write("README.md", "# Project\n\nSecond version.\n");
    fixture.commit("second");
    let review = Review::open(&fixture, Some("HEAD~1..HEAD"));
    review.comment(Side::New, "README.md", 3, 3);
    fixture.write("README.md", "working tree edits do not matter\n");
    assert_eq!(
        status(&review.sync()),
        (AnchorStatus::Exact, Some(LineRange::new(3, 3)))
    );
}

#[test]
fn stronger_context_beats_a_duplicate_at_the_original_position() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    fixture.write("calls", "before\ncall()\nafter\n");
    review.comment(Side::New, "calls", 2, 2);
    fixture.write("calls", "elsewhere\ncall()\nbefore\ncall()\nafter\n");
    assert_eq!(
        status(&review.sync()),
        (AnchorStatus::Relocated, Some(LineRange::new(4, 4)))
    );
}

#[test]
fn file_comments_keep_their_identity_across_renames_and_restarts() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    let initial = review::add_comment(
        &review.store,
        &review.session,
        "src/cache.rs",
        "whole file",
        None,
    )
    .unwrap();
    fixture.git(&["mv", "src/cache.rs", "src/middle.rs"]);
    assert_eq!(review.sync().path, "src/middle.rs");
    let later = review::add_comment(
        &review.store,
        &review.session,
        "src/middle.rs",
        "later",
        None,
    )
    .unwrap();
    review::set_resolution(
        &review.store,
        std::slice::from_ref(&initial.id),
        Resolution::Resolved,
    )
    .unwrap();
    fixture.git(&["mv", "src/middle.rs", "src/final.rs"]);
    let reopened = Review::open(&fixture, None);
    reopened.sync();
    let state = reopened.store.load().unwrap();
    assert!(
        state
            .comments
            .iter()
            .all(|c| c.path == "src/final.rs" && c.anchor.is_none())
    );
    assert_eq!(state.comments[0].original_path(), "src/cache.rs");
    assert_eq!(state.comments[1].original_path(), "src/middle.rs");
    assert!(!state.comments[0].is_open());
    assert_eq!(state.comments[1].id, later.id);
    let output = fixture.margin(&[
        "comments",
        "--all",
        "--file",
        "src/cache.rs",
        "--format",
        "json",
    ]);
    let export: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(export["comments"][0]["id"], initial.id);
    assert_eq!(export["comments"][0]["path"], "src/final.rs");
    assert!(export["comments"][0]["anchor"].is_null());

    fixture.git(&["mv", "src/final.rs", "src/cache.rs"]);
    reopened.sync();
    assert!(
        reopened
            .store
            .load()
            .unwrap()
            .comments
            .iter()
            .all(|c| c.path == "src/cache.rs")
    );
}

#[test]
fn committing_a_rename_retires_the_previous_base_path() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    review::add_comment(
        &review.store,
        &review.session,
        "src/cache.rs",
        "follow",
        None,
    )
    .unwrap();
    fixture.git(&["mv", "src/cache.rs", "src/store.rs"]);
    assert_eq!(review.sync().path, "src/store.rs");
    fixture.commit("rename");
    fixture.write("src/cache.rs", "a different file\n");
    fixture.git(&["mv", "src/store.rs", "src/final.rs"]);
    assert_eq!(review.sync().path, "src/final.rs");
}

#[test]
fn enclosing_function_distinguishes_identical_blocks_after_reordering() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    let block = |name| {
        format!(
            "fn {name}() {{\n    a();\n    b();\n    c();\n    call();\n    d();\n    e();\n    f();\n}}\n"
        )
    };
    let (a, b) = (block("first"), block("second"));
    fixture.write("calls.rs", &format!("{a}{b}"));
    review.comment(Side::New, "calls.rs", 5, 5);
    fixture.write("calls.rs", &format!("{b}{a}"));
    assert_eq!(
        status(&review.sync()),
        (AnchorStatus::Relocated, Some(LineRange::new(14, 14)))
    );
    fixture.write("calls.rs", &format!("{a}{a}"));
    assert_eq!(status(&review.sync()), (AnchorStatus::Outdated, None));
}

#[test]
fn reindentation_needs_a_consistent_shift_and_supporting_context() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    fixture.write("calls.rs", "fn f() {\n    call(\n        arg);\n}\n");
    review.comment(Side::New, "calls.rs", 2, 3);
    fixture.write(
        "calls.rs",
        "fn f() {\n    if condition {\n        call(\n            arg);\n    }\n}\n",
    );
    assert_eq!(
        status(&review.sync()),
        (AnchorStatus::Relocated, Some(LineRange::new(3, 4)))
    );
    fixture.write("calls.rs", "fn f() {\n        call(\n        arg);\n}\n");
    assert_eq!(status(&review.sync()), (AnchorStatus::Outdated, None));
    fixture.write("calls.rs", "other\n        call(\n            arg);\nend\n");
    assert_eq!(status(&review.sync()), (AnchorStatus::Outdated, None));
}

#[test]
fn older_anchors_follow_the_base_path_without_saved_rename_metadata() {
    let fixture = Fixture::new();
    let review = Review::open(&fixture, None);
    review.comment(Side::New, "src/cache.rs", 5, 5);
    fixture.git(&["mv", "src/cache.rs", "src/middle.rs"]);
    review.sync();
    let path = review.store.state_path();
    let mut legacy: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    legacy["sessions"][0]
        .as_object_mut()
        .unwrap()
        .remove("renameSources");
    legacy["comments"][0]["anchor"]
        .as_object_mut()
        .unwrap()
        .remove("enclosing");
    std::fs::write(path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    fixture.git(&["mv", "src/middle.rs", "src/final.rs"]);
    let moved = review.sync();
    assert_eq!(moved.path, "src/final.rs");
    assert_eq!(status(&moved).0, AnchorStatus::Exact);
}
