use super::highlight;
use super::{FileData, Row, RowKind, Snapshot, Span};
use crate::git::diff::{self, Blob};
use crate::git::{ChangedFile, Hunk, HunkLine, LineKind, Repo, Scope, Status, Target};
use crate::review::anchor;
use similar::{Algorithm, ChangeTag};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

const MAX_LINES: usize = 200_000;
const CACHE_ENTRIES: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub change: Option<ChangedFile>,
}

/// Highlight results keyed by file name and content hash, so they are reused
/// until the content actually changes.
#[derive(Default)]
pub struct HighlightCache {
    entries: HashMap<(String, String), Arc<Vec<Vec<Span>>>>,
}

impl HighlightCache {
    fn get(&mut self, path: &str, hash: &str, lines: &[String]) -> Arc<Vec<Vec<Span>>> {
        let name = path.rsplit('/').next().unwrap_or(path).to_owned();
        let key = (name, hash.to_owned());
        if let Some(found) = self.entries.get(&key) {
            return found.clone();
        }
        if self.entries.len() >= CACHE_ENTRIES {
            self.entries.clear();
        }
        let spans = Arc::new(highlight::highlight(path, lines));
        self.entries.insert(key, spans.clone());
        spans
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
}

fn snapshot(
    blob: Blob,
    path: &str,
    revision: Option<&str>,
    cache: &mut HighlightCache,
) -> Result<Snapshot, String> {
    let bytes = match blob {
        Blob::Bytes(bytes) => bytes,
        Blob::Missing => return Err("File is not available".to_owned()),
        Blob::Directory => return Err("Cannot display a folder or submodule".to_owned()),
        Blob::TooLarge(size) => {
            return Err(format!(
                "File is too large to display ({})",
                megabytes(size)
            ));
        }
    };
    if bytes.iter().take(8_192).any(|byte| *byte == 0) {
        return Err("Binary file not shown".to_owned());
    }
    let hash = anchor::content_hash(&bytes);
    let Ok(text) = String::from_utf8(bytes) else {
        return Err("Unsupported text encoding (not UTF-8)".to_owned());
    };
    let lines = anchor::split_lines(&text);
    if lines.len() > MAX_LINES {
        return Err(format!(
            "File is too large to display ({} lines)",
            lines.len()
        ));
    }
    let spans = cache.get(path, &hash, &lines);
    Ok(Snapshot {
        lines,
        spans,
        hash,
        revision: revision.map(str::to_owned),
    })
}

/// Reads both sides of a file and its diff. Runs on the worker thread.
pub fn load(
    repo: &Repo,
    scope: &Scope,
    entry: &FileEntry,
    context: u32,
    cache: &mut HighlightCache,
) -> FileData {
    let change = entry.change.as_ref();
    let status = change.map(|c| c.status);
    let mut data = FileData {
        path: entry.path.clone(),
        old_path: change.and_then(|c| c.old_path.clone()),
        status,
        old: None,
        new: None,
        hunks: Vec::new(),
        note: None,
    };
    if status != Some(Status::Deleted) {
        let (blob, revision) = match &scope.target {
            Target::WorkingTree => (diff::read_worktree(repo, &entry.path), None),
            Target::Commit(oid) => (
                diff::read_revision(repo, oid, &entry.path),
                Some(oid.as_str()),
            ),
        };
        match snapshot(blob, &entry.path, revision, cache) {
            Ok(snapshot) => data.new = Some(snapshot),
            Err(note) => {
                data.note = Some(note);
                return data;
            }
        }
    }
    let has_old = matches!(
        status,
        Some(Status::Modified | Status::Deleted | Status::Renamed | Status::TypeChanged)
    );
    if let (true, Some(base)) = (has_old, scope.base_oid.as_deref()) {
        let old_path = data.old_path.as_deref().unwrap_or(&entry.path);
        match snapshot(
            diff::read_revision(repo, base, old_path),
            old_path,
            Some(base),
            cache,
        ) {
            Ok(snapshot) => data.old = Some(snapshot),
            Err(note) if status == Some(Status::Deleted) => {
                data.note = Some(note);
                return data;
            }
            Err(_) => {}
        }
    }
    match change {
        None => {}
        Some(file) if file.status == Status::Untracked => {
            let lines = data.new.as_ref().map(|s| s.lines.as_slice()).unwrap_or(&[]);
            if !lines.is_empty() {
                data.hunks.push(Hunk {
                    old_start: 1,
                    old_len: 0,
                    new_start: 1,
                    new_len: lines.len() as u32,
                    section: String::new(),
                    lines: lines
                        .iter()
                        .map(|text| HunkLine {
                            kind: LineKind::Addition,
                            text: text.clone(),
                        })
                        .collect(),
                });
            }
        }
        Some(file) => match diff::file_diff(repo, scope, file, context) {
            Ok(parsed) if parsed.binary => data.note = Some("Binary file not shown".to_owned()),
            Ok(parsed) => data.hunks = parsed.hunks,
            Err(err) => data.note = Some(format!("Could not compute diff: {err}")),
        },
    }
    data
}

fn plain(kind: RowKind, old: Option<u32>, new: Option<u32>, text: String) -> Row {
    Row {
        kind,
        old,
        new,
        text,
        emphasis: Vec::new(),
    }
}

/// Unified diff rows. Unchanged regions between hunks are folded unless their
/// starting new-side line is listed in `expanded`.
pub fn diff_rows(data: &FileData, expanded: &BTreeSet<u32>, intraline: bool) -> Vec<Row> {
    let by_new = data.new.is_some();
    let context: &[String] = data
        .new
        .as_ref()
        .or(data.old.as_ref())
        .map(|s| s.lines.as_slice())
        .unwrap_or(&[]);
    let mut rows = Vec::new();
    let (mut old_pos, mut new_pos) = (1u32, 1u32);
    let gap = |rows: &mut Vec<Row>, old_pos: u32, new_pos: u32, len: u32| {
        if len == 0 {
            return;
        }
        if !expanded.contains(&new_pos) {
            let text = format!("{len} unchanged line{}", if len == 1 { "" } else { "s" });
            rows.push(plain(
                RowKind::Fold { len },
                Some(old_pos),
                Some(new_pos),
                text,
            ));
            return;
        }
        for offset in 0..len {
            let index = if by_new { new_pos } else { old_pos } + offset - 1;
            let text = context.get(index as usize).cloned().unwrap_or_default();
            rows.push(plain(
                RowKind::Context,
                Some(old_pos + offset),
                Some(new_pos + offset),
                text,
            ));
        }
    };
    for hunk in &data.hunks {
        gap(
            &mut rows,
            old_pos,
            new_pos,
            hunk.new_start.saturating_sub(new_pos),
        );
        (old_pos, new_pos) = (hunk.old_start, hunk.new_start);
        rows.push(plain(RowKind::HunkHeader, None, None, hunk.header()));
        let first = rows.len();
        for line in &hunk.lines {
            let (kind, old, new) = match line.kind {
                LineKind::Context => (RowKind::Context, Some(old_pos), Some(new_pos)),
                LineKind::Addition => (RowKind::Addition, None, Some(new_pos)),
                LineKind::Deletion => (RowKind::Deletion, Some(old_pos), None),
            };
            old_pos += u32::from(old.is_some());
            new_pos += u32::from(new.is_some());
            rows.push(plain(kind, old, new, line.text.clone()));
        }
        if intraline {
            mark_intraline(&mut rows[first..]);
        }
    }
    let position = if by_new { new_pos } else { old_pos };
    let trailing = (context.len() as u32 + 1).saturating_sub(position);
    if !data.hunks.is_empty() {
        gap(&mut rows, old_pos, new_pos, trailing);
    }
    rows
}

/// The complete file. Lines added by the review scope keep their `Addition`
/// kind so the gutter can hint at them.
pub fn source_rows(data: &FileData) -> Vec<Row> {
    if let Some(new) = &data.new {
        let mut added = BTreeSet::new();
        for hunk in &data.hunks {
            let mut line = hunk.new_start;
            for entry in &hunk.lines {
                if entry.kind == LineKind::Addition {
                    added.insert(line);
                }
                line += u32::from(entry.kind != LineKind::Deletion);
            }
        }
        return new
            .lines
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let line = index as u32 + 1;
                let kind = if added.contains(&line) {
                    RowKind::Addition
                } else {
                    RowKind::Context
                };
                plain(kind, None, Some(line), text.clone())
            })
            .collect();
    }
    data.old
        .iter()
        .flat_map(|old| old.lines.iter().enumerate())
        .map(|(index, text)| plain(RowKind::Context, Some(index as u32 + 1), None, text.clone()))
        .collect()
}

fn mark_intraline(rows: &mut [Row]) {
    let mut index = 0;
    while index < rows.len() {
        if rows[index].kind != RowKind::Deletion {
            index += 1;
            continue;
        }
        let deletions = rows[index..]
            .iter()
            .take_while(|row| row.kind == RowKind::Deletion)
            .count();
        let additions = rows[index + deletions..]
            .iter()
            .take_while(|row| row.kind == RowKind::Addition)
            .count();
        if deletions == additions {
            for pair in 0..deletions {
                let (old, new) = (index + pair, index + deletions + pair);
                if let Some((removed, inserted)) = intraline(&rows[old].text, &rows[new].text) {
                    rows[old].emphasis = removed;
                    rows[new].emphasis = inserted;
                }
            }
        }
        index += deletions + additions;
    }
}

type Ranges = Vec<Range<usize>>;

fn push_range(ranges: &mut Vec<Range<usize>>, start: usize, len: usize) {
    match ranges.last_mut() {
        Some(last) if last.end == start => last.end += len,
        _ => ranges.push(start..start + len),
    }
}

/// Word-level differences between a removed line and its replacement, or
/// `None` when the lines have too little in common to be worth marking.
fn intraline(old: &str, new: &str) -> Option<(Ranges, Ranges)> {
    if old.len() > 500 || new.len() > 500 || old.trim().is_empty() || new.trim().is_empty() {
        return None;
    }
    let weight = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
    let (mut removed, mut inserted) = (Vec::new(), Vec::new());
    let (mut old_at, mut new_at, mut shared) = (0usize, 0usize, 0usize);
    for (tag, text) in similar::utils::diff_words(Algorithm::Myers, old, new) {
        match tag {
            ChangeTag::Equal => {
                shared += weight(text);
                old_at += text.len();
                new_at += text.len();
            }
            ChangeTag::Delete => {
                push_range(&mut removed, old_at, text.len());
                old_at += text.len();
            }
            ChangeTag::Insert => {
                push_range(&mut inserted, new_at, text.len());
                new_at += text.len();
            }
        }
    }
    let larger = weight(old).max(weight(new));
    (shared * 5 >= larger * 2).then_some((removed, inserted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::parse_unified;

    fn snap(text: &str) -> Snapshot {
        Snapshot {
            lines: anchor::split_lines(text),
            spans: Arc::new(Vec::new()),
            hash: anchor::content_hash(text.as_bytes()),
            revision: None,
        }
    }

    fn data() -> FileData {
        let old: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        let new = old
            .replace("line 10\n", "line ten\nline ten and a half\n")
            .replace("line 18\n", "");
        let diff = "@@ -9,3 +9,4 @@ section\n line 9\n-line 10\n+line ten\n+line ten and a half\n line 11\n@@ -17,3 +18,2 @@\n line 17\n-line 18\n line 19\n";
        FileData {
            path: "f.txt".into(),
            old_path: None,
            status: Some(Status::Modified),
            old: Some(snap(&old)),
            new: Some(snap(&new)),
            hunks: parse_unified(diff).hunks,
            note: None,
        }
    }

    #[test]
    fn diff_rows_fold_unchanged_regions_and_number_both_sides() {
        let rows = diff_rows(&data(), &BTreeSet::new(), false);
        assert_eq!(rows[0].kind, RowKind::Fold { len: 8 });
        assert_eq!((rows[0].old, rows[0].new), (Some(1), Some(1)));
        assert_eq!(rows[1].kind, RowKind::HunkHeader);
        assert_eq!((rows[2].old, rows[2].new), (Some(9), Some(9)));
        assert_eq!(
            (rows[3].kind, rows[3].old, rows[3].new),
            (RowKind::Deletion, Some(10), None)
        );
        assert_eq!((rows[5].kind, rows[5].new), (RowKind::Addition, Some(11)));
        assert_eq!((rows[6].old, rows[6].new), (Some(11), Some(12)));
        assert_eq!(rows[7].kind, RowKind::Fold { len: 5 });
        assert_eq!((rows[7].old, rows[7].new), (Some(12), Some(13)));
        let last = rows.last().unwrap();
        assert_eq!(
            (last.kind, last.old, last.new),
            (RowKind::Fold { len: 1 }, Some(20), Some(20))
        );
        assert_eq!(last.text, "1 unchanged line");
    }

    #[test]
    fn expanding_a_fold_yields_context_rows_from_the_snapshot() {
        let rows = diff_rows(&data(), &BTreeSet::from([13]), false);
        let expanded: Vec<&Row> = rows.iter().filter(|r| r.new == Some(13)).collect();
        assert_eq!(expanded.len(), 1);
        assert_eq!(expanded[0].kind, RowKind::Context);
        assert_eq!(expanded[0].old, Some(12));
        assert_eq!(expanded[0].text, "line 12");
    }

    #[test]
    fn source_rows_cover_the_whole_file_and_mark_additions() {
        let rows = source_rows(&data());
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[9].kind, RowKind::Addition);
        assert_eq!(rows[10].kind, RowKind::Addition);
        assert_eq!(rows[11].kind, RowKind::Context);
        assert_eq!(rows[19].new, Some(20));
    }

    #[test]
    fn old_lines_map_to_new_lines_through_hunks() {
        let data = data();
        assert_eq!(data.old_to_new(5), 5);
        assert_eq!(data.old_to_new(11), 12);
        assert_eq!(data.old_to_new(12), 13);
        assert_eq!(data.old_to_new(20), 20);
        let mut data = data;
        data.hunks = parse_unified("@@ -1,5 +1,4 @@\n before\n-a\n-b\n-c\n+A\n+B\n after\n").hunks;
        assert_eq!(data.old_to_new(3), 3);
        assert_eq!(data.old_to_new(4), 3);
        assert_eq!(data.old_to_new(5), 4);
    }

    #[test]
    fn intraline_marks_only_the_changed_words() {
        let (removed, inserted) = intraline("    fetch(key, 1)", "    fetch(key, 2)").unwrap();
        assert_eq!(&"    fetch(key, 1)"[removed[0].clone()], "1)");
        assert_eq!(&"    fetch(key, 2)"[inserted[0].clone()], "2)");
        assert!(intraline("alpha beta gamma", "completely different words").is_none());
    }
}
