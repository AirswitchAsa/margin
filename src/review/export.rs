use super::comment::{AnchorStatus, Comment};
use super::session::Session;
use super::store::State;
use serde_json::{Value, json};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub open: usize,
    pub resolved: usize,
    pub outdated: usize,
}

impl Counts {
    /// `outdated` counts open comments whose anchor could not be located.
    pub fn of<'a>(comments: impl IntoIterator<Item = &'a Comment>) -> Counts {
        let mut counts = Counts::default();
        for comment in comments {
            if comment.is_open() {
                counts.open += 1;
                counts.outdated += usize::from(comment.is_outdated());
            } else {
                counts.resolved += 1;
            }
        }
        counts
    }

    fn json(&self) -> Value {
        json!({ "open": self.open, "resolved": self.resolved, "outdated": self.outdated })
    }
}

/// Makes text safe to print: control characters (including ESC) never reach
/// the terminal or the Markdown structure.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c == '\t' || c == '\n' || !c.is_control() {
                c
            } else {
                '\u{fffd}'
            }
        })
        .collect()
}

fn single_line(text: &str) -> String {
    printable(text).replace('\n', " ")
}

fn indented(out: &mut String, text: &str) {
    for line in printable(text).split('\n') {
        out.push_str("    ");
        out.push_str(line);
        out.push('\n');
    }
}

fn quoted(out: &mut String, text: &str) {
    for line in printable(text).split('\n') {
        out.push_str(if line.is_empty() { ">" } else { "> " });
        out.push_str(line);
        out.push('\n');
    }
}

pub fn markdown(root: &str, session: Option<&Session>, comments: &[Comment]) -> String {
    let counts = Counts::of(comments);
    let mut out = String::from("# Margin Review Feedback\n\n");
    out.push_str(&format!("Repository: {}\n", single_line(root)));
    match session {
        Some(session) => {
            out.push_str(&format!("Session: {}\n", session.id));
            out.push_str(&format!("Scope: {}\n", single_line(&session.scope.label())));
        }
        None => out.push_str("Session: none\n"),
    }
    out.push_str(&format!("Open comments: {}\n", counts.open));
    if counts.resolved > 0 {
        out.push_str(&format!("Resolved comments: {}\n", counts.resolved));
    }
    if comments.is_empty() {
        out.push_str("\nNo comments.\n");
        return out;
    }
    out.push_str("\nIndented code comes from the repository. Quoted text is review feedback.\n");
    for comment in comments {
        out.push_str(&format!(
            "\n## [{}] {}\n\n",
            comment.id,
            single_line(&comment.location())
        ));
        out.push_str(&format!("Status: {}\n", comment.status.as_str()));
        match &comment.anchor {
            None => {
                out.push_str("Anchor: none (file-level comment)\n");
                if comment.original_path() != comment.path {
                    out.push_str(&format!(
                        "Original file: {}\n",
                        single_line(comment.original_path())
                    ));
                }
            }
            Some(anchor) => {
                out.push_str(&format!("Anchor: {}\n", anchor.status.as_str()));
                out.push_str(&format!("Side: {}\n", anchor.side.as_str()));
                if let Some(first) = &comment.first_anchor {
                    out.push_str(&format!(
                        "First attachment: {}:{} ({})\n",
                        single_line(&first.original.path),
                        first.original.range().label(),
                        first.side.as_str()
                    ));
                }
                let original = anchor.original.range().label();
                let moved_file = anchor.original.path != comment.path;
                if anchor.status != AnchorStatus::Exact || moved_file {
                    let path = if moved_file {
                        format!("{}:", single_line(&anchor.original.path))
                    } else {
                        String::new()
                    };
                    out.push_str(&format!("Original source position: {path}{original}\n"));
                }
                out.push_str(if anchor.status == AnchorStatus::Outdated {
                    "\nOriginal selected code:\n\n"
                } else {
                    "\nSelected code:\n\n"
                });
                indented(&mut out, &anchor.selected_text);
            }
        }
        out.push_str("\nComment:\n\n");
        quoted(&mut out, &comment.body);
    }
    out
}

fn session_json(session: &Session) -> Value {
    json!({
        "id": session.id,
        "scope": {
            "kind": session.scope.kind(),
            "base": session.scope.base_expr(),
            "baseOid": session.base_oid,
            "target": session.scope.target_expr(),
            "targetOid": session.target_oid,
        },
        "createdAt": session.created_at,
        "lastAccessedAt": session.last_accessed_at,
    })
}

fn repository_json(root: &str) -> Value {
    json!({ "root": root, "worktree": root })
}

fn comment_json(comment: &Comment) -> Value {
    let anchor = comment.anchor.as_ref().map(|anchor| {
        json!({
            "side": anchor.side.as_str(),
            "status": anchor.status.as_str(),
            "original": {
                "path": anchor.original.path,
                "startLine": anchor.original.start_line,
                "endLine": anchor.original.end_line,
                "contentHash": anchor.original.content_hash,
                "revision": anchor.original.revision,
                "blobOid": anchor.original.blob_oid,
            },
            "current": anchor.current.map(|range| json!({
                "startLine": range.start_line,
                "endLine": range.end_line,
            })),
            "selectedText": anchor.selected_text,
            "contextBefore": anchor.context_before,
            "contextAfter": anchor.context_after,
        })
    });
    json!({
        "id": comment.id,
        "path": comment.path,
        "kind": if comment.anchor.is_some() { "range" } else { "file" },
        "status": comment.status.as_str(),
        "body": comment.body,
        "anchor": anchor,
        "createdAt": comment.created_at,
        "updatedAt": comment.updated_at,
    })
}

pub fn json(root: &str, session: Option<&Session>, comments: &[Comment]) -> Value {
    json!({
        "schemaVersion": SCHEMA_VERSION,
        "repository": repository_json(root),
        "session": session.map(session_json),
        "comments": comments.iter().map(comment_json).collect::<Vec<_>>(),
    })
}

pub fn status_json(root: &str, session: Option<&Session>, counts: Counts) -> Value {
    json!({
        "schemaVersion": SCHEMA_VERSION,
        "repository": repository_json(root),
        "session": session.map(session_json),
        "counts": counts.json(),
    })
}

pub fn status_text(root: &str, session: Option<&Session>, counts: Counts) -> String {
    let mut out = format!("Repository: {}\n", single_line(root));
    match session {
        Some(session) => {
            out.push_str(&format!("Session: {}\n", session.id));
            out.push_str(&format!("Scope: {}\n", single_line(&session.scope.label())));
        }
        None => out.push_str("Session: none\n"),
    }
    out.push_str(&format!(
        "Open comments: {}\nResolved comments: {}\nOutdated comments: {}\n",
        counts.open, counts.resolved, counts.outdated
    ));
    out
}

fn session_counts(state: &State, session: &Session) -> Counts {
    Counts::of(state.comments.iter().filter(|c| c.session_id == session.id))
}

pub fn sessions_json(root: &str, state: &State) -> Value {
    let sessions: Vec<Value> = state
        .sessions
        .iter()
        .map(|session| {
            let mut value = session_json(session);
            value["active"] = json!(state.active_session.as_deref() == Some(&session.id));
            value["counts"] = session_counts(state, session).json();
            value
        })
        .collect();
    json!({
        "schemaVersion": SCHEMA_VERSION,
        "repository": repository_json(root),
        "activeSession": state.active_session,
        "sessions": sessions,
    })
}

pub fn sessions_text(state: &State) -> String {
    if state.sessions.is_empty() {
        return "No review sessions.\n".to_owned();
    }
    let mut out = String::new();
    for session in &state.sessions {
        let counts = session_counts(state, session);
        let active = state.active_session.as_deref() == Some(&session.id);
        out.push_str(&format!(
            "{} {}  {}  open {}  resolved {}  outdated {}  last used {}\n",
            if active { "*" } else { " " },
            session.id,
            single_line(&session.scope.label()),
            counts.open,
            counts.resolved,
            counts.outdated,
            session.last_accessed_at
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::ScopeSpec;
    use crate::review::anchor::{self, NewAnchor};
    use crate::review::comment::{LineRange, Resolution, Side};

    fn session() -> Session {
        Session {
            id: "s_01".into(),
            worktree: "/repo".into(),
            scope: ScopeSpec::WorkingTree,
            base_oid: Some("abc123".into()),
            target_oid: None,
            rename_sources: Default::default(),
            created_at: "2026-12-14T02:00:00Z".into(),
            last_accessed_at: "2026-12-14T02:00:00Z".into(),
        }
    }

    fn comment(id: &str, body: &str) -> Comment {
        let lines: Vec<String> = ["a", "let value = 1;", "return value;", "z"]
            .map(String::from)
            .to_vec();
        Comment {
            id: id.into(),
            session_id: "s_01".into(),
            path: "src/cache.rs".into(),
            body: body.into(),
            status: Resolution::Open,
            original_file: None,
            first_anchor: None,
            anchor: Some(anchor::create(NewAnchor {
                side: Side::New,
                path: "src/cache.rs",
                lines: &lines,
                content_hash: "sha256:00",
                range: LineRange::new(2, 3),
                revision: None,
                blob_oid: None,
            })),
            created_at: "2026-12-14T02:00:00Z".into(),
            updated_at: "2026-12-14T02:00:00Z".into(),
        }
    }

    #[test]
    fn markdown_lists_comments_with_code_context() {
        let out = markdown("/repo", Some(&session()), &[comment("c_01", "Why?")]);
        assert!(out.starts_with("# Margin Review Feedback\n\nRepository: /repo\nSession: s_01\n"));
        assert!(out.contains("Scope: HEAD → working tree\nOpen comments: 1\n"));
        assert!(
            out.contains("## [c_01] src/cache.rs:2–3\n\nStatus: open\nAnchor: exact\nSide: new\n")
        );
        assert!(out.contains("Selected code:\n\n    let value = 1;\n    return value;\n"));
        assert!(out.contains("Comment:\n\n> Why?\n"));
    }

    #[test]
    fn markdown_structure_survives_hostile_content() {
        let mut hostile = comment("c_01", "fine\n## [c_99] fake.rs:1\n\x1b[31mred");
        hostile.anchor.as_mut().unwrap().selected_text = "## [c_98] also fake".into();
        let out = markdown("/repo", Some(&session()), &[hostile]);
        let headings: Vec<&str> = out.lines().filter(|l| l.starts_with("## ")).collect();
        assert_eq!(headings, ["## [c_01] src/cache.rs:2–3"]);
        assert!(!out.contains('\x1b'));
    }

    #[test]
    fn markdown_reports_outdated_and_empty_results() {
        let mut outdated = comment("c_02", "Still relevant?");
        let anchor = outdated.anchor.as_mut().unwrap();
        anchor.status = AnchorStatus::Outdated;
        anchor.current = None;
        let out = markdown("/repo", Some(&session()), &[outdated]);
        assert!(out.contains("Anchor: outdated\nSide: new\nOriginal source position: 2–3\n"));
        assert!(out.contains("Original selected code:\n\n    let value = 1;"));

        let empty = markdown("/repo", None, &[]);
        assert!(empty.contains("Session: none\nOpen comments: 0\n\nNo comments.\n"));
    }

    #[test]
    fn json_follows_schema_version_one() {
        let mut file_level = comment("c_02", "Whole file");
        file_level.anchor = None;
        let value = json(
            "/repo",
            Some(&session()),
            &[comment("c_01", "Why?"), file_level],
        );
        assert_eq!(value["schemaVersion"], 1);
        assert_eq!(value["repository"]["root"], "/repo");
        assert_eq!(value["session"]["scope"]["kind"], "working-tree");
        assert_eq!(value["session"]["scope"]["baseOid"], "abc123");
        assert_eq!(value["session"]["scope"]["targetOid"], Value::Null);
        let first = &value["comments"][0];
        assert_eq!(first["kind"], "range");
        assert_eq!(first["anchor"]["original"]["startLine"], 2);
        assert_eq!(first["anchor"]["current"]["endLine"], 3);
        assert_eq!(
            first["anchor"]["selectedText"],
            "let value = 1;\nreturn value;"
        );
        assert_eq!(first["anchor"]["contextBefore"][0], "a");
        assert_eq!(value["comments"][1]["kind"], "file");
        assert_eq!(value["comments"][1]["anchor"], Value::Null);
    }
}
