use super::comment::{Anchor, AnchorStatus, LineRange, Original, Side};
use sha2::{Digest, Sha256};

pub const CONTEXT_LINES: usize = 3;

pub fn content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(71);
    hex.push_str("sha256:");
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

pub fn split_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|line| line.trim_end_matches('\r').to_owned())
        .collect();
    if text.ends_with('\n') || text.is_empty() {
        lines.pop();
    }
    lines
}

pub struct NewAnchor<'a> {
    pub side: Side,
    pub path: &'a str,
    pub lines: &'a [String],
    pub content_hash: &'a str,
    pub range: LineRange,
    pub revision: Option<String>,
    pub blob_oid: Option<String>,
}

pub fn create(new: NewAnchor<'_>) -> Anchor {
    let start = (new.range.start_line as usize).clamp(1, new.lines.len().max(1));
    let end = (new.range.end_line as usize).clamp(start, new.lines.len().max(start));
    let slice = |from: usize, to: usize| -> Vec<String> {
        new.lines
            .get(from.min(new.lines.len())..to.min(new.lines.len()))
            .unwrap_or_default()
            .to_vec()
    };
    Anchor {
        side: new.side,
        status: AnchorStatus::Exact,
        original: Original {
            path: new.path.to_owned(),
            start_line: start as u32,
            end_line: end as u32,
            content_hash: new.content_hash.to_owned(),
            revision: new.revision,
            blob_oid: new.blob_oid,
        },
        current: Some(LineRange::new(start as u32, end as u32)),
        selected_text: slice(start - 1, end).join("\n"),
        enclosing: enclosing(new.lines, start - 1)
            .into_iter()
            .map(str::to_owned)
            .collect(),
        context_before: slice(start.saturating_sub(1 + CONTEXT_LINES), start - 1),
        context_after: slice(end, end + CONTEXT_LINES),
    }
}

fn enclosing(lines: &[String], start: usize) -> Vec<&str> {
    let Some(line) = lines.get(start) else {
        return Vec::new();
    };
    let mut indent = line.len() - line.trim_start().len();
    let mut parents = Vec::new();
    for line in lines[..start].iter().rev().take(128) {
        if indent == 0 || parents.len() == 3 {
            break;
        }
        let text = line.trim_start();
        let depth = line.len() - text.len();
        if depth < indent && text.len() <= 512 && text.chars().any(char::is_alphanumeric) {
            parents.push(text.trim_end());
            indent = depth;
        }
    }
    parents
}

fn reindented(lines: &[String], wanted: &[&str]) -> bool {
    let mut shift = None;
    for (have, want) in lines.iter().zip(wanted) {
        if have.trim() != want.trim() {
            return false;
        }
        if !have.trim().is_empty() {
            let delta = have.trim_end().len() as isize - want.trim_end().len() as isize;
            if shift.is_some_and(|prior| prior != delta) {
                return false;
            }
            shift = Some(delta);
        }
    }
    true
}

fn same(a: &str, b: &str) -> bool {
    a.trim_end() == b.trim_end()
}

fn matches_at(lines: &[String], start: usize, wanted: &[&str]) -> bool {
    lines
        .get(start..start + wanted.len())
        .is_some_and(|window| window.iter().zip(wanted).all(|(a, b)| same(a, b)))
}

/// Count matching neighbours until a difference, ignoring blank lines as evidence.
fn context_score(lines: &[String], start: usize, len: usize, anchor: &Anchor) -> usize {
    let before = anchor
        .context_before
        .iter()
        .rev()
        .enumerate()
        .take_while(|(i, want)| {
            start
                .checked_sub(i + 1)
                .and_then(|at| lines.get(at))
                .is_some_and(|have| same(have, want))
        })
        .filter(|(_, line)| !line.trim().is_empty())
        .count();
    let after = anchor
        .context_after
        .iter()
        .enumerate()
        .take_while(|(i, want)| {
            lines
                .get(start + len + i)
                .is_some_and(|have| same(have, want))
        })
        .filter(|(_, line)| !line.trim().is_empty())
        .count();
    before + after
}

pub fn relocate(
    anchor: &Anchor,
    current_hash: &str,
    lines: &[String],
) -> (AnchorStatus, Option<LineRange>) {
    let original = anchor.original.range();
    if current_hash == anchor.original.content_hash {
        return (AnchorStatus::Exact, Some(original));
    }
    let wanted: Vec<&str> = anchor.selected_text.split('\n').collect();
    if wanted.iter().all(|line| line.trim().is_empty()) {
        return if matches_at(
            lines,
            original.start_line.saturating_sub(1) as usize,
            &wanted,
        ) {
            (AnchorStatus::Exact, Some(original))
        } else {
            (AnchorStatus::Outdated, None)
        };
    }
    let mut best = None;
    let mut tied = false;
    for (start, window) in lines.windows(wanted.len()).enumerate() {
        let exact = matches_at(lines, start, &wanted);
        if !exact && !reindented(window, &wanted) {
            continue;
        }
        let parents = enclosing(lines, start);
        let shared = anchor
            .enclosing
            .iter()
            .filter(|p| parents.contains(&p.as_str()))
            .count();
        let context = context_score(lines, start, wanted.len(), anchor);
        if !exact && shared == 0 && context == 0 {
            continue;
        }
        let score = (shared, context, exact);
        match best {
            Some((prior, _)) if prior > score => {}
            Some((prior, _)) if prior == score => tied = true,
            _ => {
                best = Some((score, start));
                tied = false;
            }
        }
    }
    let chosen = best.filter(|_| !tied);
    match chosen {
        Some(((_, _, exact), start)) => (
            if exact && start + 1 == original.start_line as usize {
                AnchorStatus::Exact
            } else {
                AnchorStatus::Relocated
            },
            Some(LineRange::new(
                start as u32 + 1,
                (start + wanted.len()) as u32,
            )),
        ),
        None => (AnchorStatus::Outdated, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        split_lines(text)
    }

    fn anchor_on(text: &str, start: u32, end: u32) -> Anchor {
        let lines = lines(text);
        create(NewAnchor {
            side: Side::New,
            path: "src/lib.rs",
            lines: &lines,
            content_hash: &content_hash(text.as_bytes()),
            range: LineRange::new(start, end),
            revision: None,
            blob_oid: None,
        })
    }

    fn check(anchor: &Anchor, text: &str) -> (AnchorStatus, Option<LineRange>) {
        relocate(anchor, &content_hash(text.as_bytes()), &lines(text))
    }

    const SOURCE: &str = "fn a() {\n    one();\n}\n\nfn b() {\n    two();\n    three();\n}\n";

    #[test]
    fn captures_selection_and_context() {
        let anchor = anchor_on(SOURCE, 6, 7);
        assert_eq!(anchor.selected_text, "    two();\n    three();");
        assert_eq!(anchor.context_before, ["}", "", "fn b() {"]);
        assert_eq!(anchor.context_after, ["}"]);
        assert_eq!(anchor.current, Some(LineRange::new(6, 7)));
    }

    #[test]
    fn unchanged_snapshot_is_exact() {
        let anchor = anchor_on(SOURCE, 6, 7);
        assert_eq!(
            check(&anchor, SOURCE),
            (AnchorStatus::Exact, Some(LineRange::new(6, 7)))
        );
    }

    #[test]
    fn edits_elsewhere_keep_the_anchor_exact() {
        let anchor = anchor_on(SOURCE, 2, 2);
        let edited = SOURCE.replace("three", "four");
        assert_eq!(
            check(&anchor, &edited),
            (AnchorStatus::Exact, Some(LineRange::new(2, 2)))
        );
    }

    #[test]
    fn moved_code_is_relocated() {
        let anchor = anchor_on(SOURCE, 6, 7);
        let edited = format!("// header\n// more\n{SOURCE}");
        assert_eq!(
            check(&anchor, &edited),
            (AnchorStatus::Relocated, Some(LineRange::new(8, 9)))
        );
        assert_eq!(anchor.original.range(), LineRange::new(6, 7));
    }

    #[test]
    fn rewritten_code_is_outdated() {
        let anchor = anchor_on(SOURCE, 6, 7);
        let edited = SOURCE.replace("two();", "2;");
        assert_eq!(check(&anchor, &edited), (AnchorStatus::Outdated, None));
    }

    #[test]
    fn context_disambiguates_duplicates() {
        let source = "fn a() {\n    call();\n}\nfn b() {\n    call();\n}\n";
        let anchor = anchor_on(source, 5, 5);
        let edited = format!("use x;\n{source}");
        assert_eq!(
            check(&anchor, &edited),
            (AnchorStatus::Relocated, Some(LineRange::new(6, 6)))
        );
    }

    #[test]
    fn ambiguous_duplicates_are_outdated() {
        let source = "x\n    call();\ny\n";
        let anchor = anchor_on(source, 2, 2);
        let edited = "p\nq\nr\n    call();\ns\n    call();\nt\n";
        assert_eq!(check(&anchor, edited), (AnchorStatus::Outdated, None));
    }

    #[test]
    fn a_previous_line_number_does_not_break_a_tie() {
        let mut anchor = anchor_on(SOURCE, 2, 2);
        anchor.status = AnchorStatus::Relocated;
        anchor.current = Some(LineRange::new(4, 4));
        let edited = "a\nb\nc\n    one();\nd\n    one();\n";
        assert_eq!(check(&anchor, edited), (AnchorStatus::Outdated, None));
    }
}
