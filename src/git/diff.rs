use super::{ChangedFile, Repo, Scope, Target};
use anyhow::Result;
use std::fs;

pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Addition,
    Deletion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkLine {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// First old line covered by the hunk. For pure insertions this is the
    /// line the insertion precedes, so line arithmetic stays uniform.
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    pub section: String,
    pub lines: Vec<HunkLine>,
}

impl Hunk {
    pub fn header(&self) -> String {
        let old = if self.old_len == 0 {
            self.old_start - 1
        } else {
            self.old_start
        };
        let new = if self.new_len == 0 {
            self.new_start - 1
        } else {
            self.new_start
        };
        let mut text = format!("@@ -{old},{} +{new},{} @@", self.old_len, self.new_len);
        if !self.section.is_empty() {
            text.push(' ');
            text.push_str(&self.section);
        }
        text
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedDiff {
    pub binary: bool,
    pub hunks: Vec<Hunk>,
}

fn parse_range(text: &str) -> Option<(u32, u32)> {
    let text = &text[1..];
    match text.split_once(',') {
        Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

fn parse_hunk_header(line: &str) -> Option<Hunk> {
    let rest = line.strip_prefix("@@ ")?;
    let (ranges, section) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(' ')?;
    let (old_start, old_len) = parse_range(old)?;
    let (new_start, new_len) = parse_range(new)?;
    Some(Hunk {
        old_start: if old_len == 0 {
            old_start + 1
        } else {
            old_start
        },
        old_len,
        new_start: if new_len == 0 {
            new_start + 1
        } else {
            new_start
        },
        new_len,
        section: section.trim().to_owned(),
        lines: Vec::new(),
    })
}

pub fn parse_unified(text: &str) -> ParsedDiff {
    let mut diff = ParsedDiff::default();
    let (mut old_left, mut new_left) = (0u32, 0u32);
    for line in text.split('\n') {
        if old_left == 0 && new_left == 0 {
            if let Some(hunk) = line
                .starts_with("@@ ")
                .then(|| parse_hunk_header(line))
                .flatten()
            {
                (old_left, new_left) = (hunk.old_len, hunk.new_len);
                diff.hunks.push(hunk);
            } else if diff.hunks.is_empty()
                && (line.starts_with("Binary files ") || line.starts_with("GIT binary patch"))
            {
                diff.binary = true;
            }
            continue;
        }
        let kind = match line.as_bytes().first() {
            Some(b' ') | None => LineKind::Context,
            Some(b'+') => LineKind::Addition,
            Some(b'-') => LineKind::Deletion,
            _ => continue,
        };
        if kind != LineKind::Addition {
            old_left = old_left.saturating_sub(1);
        }
        if kind != LineKind::Deletion {
            new_left = new_left.saturating_sub(1);
        }
        if let Some(hunk) = diff.hunks.last_mut() {
            hunk.lines.push(HunkLine {
                kind,
                text: line
                    .get(1..)
                    .unwrap_or("")
                    .trim_end_matches('\r')
                    .to_owned(),
            });
        }
    }
    diff
}

pub fn file_diff(
    repo: &Repo,
    scope: &Scope,
    file: &ChangedFile,
    context: u32,
) -> Result<ParsedDiff> {
    let unified = format!("-U{context}");
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "-M",
        &unified,
        &scope.base_tree,
    ];
    if let Target::Commit(oid) = &scope.target {
        args.push(oid);
    }
    args.push("--");
    args.push(&file.path);
    if let Some(old) = &file.old_path {
        args.push(old);
    }
    let out = repo.git(&args)?;
    Ok(parse_unified(&String::from_utf8_lossy(&out)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blob {
    Bytes(Vec<u8>),
    Missing,
    Directory,
    TooLarge(u64),
}

pub fn read_worktree(repo: &Repo, path: &str) -> Blob {
    let full = repo.root.join(path);
    let Ok(meta) = fs::symlink_metadata(&full) else {
        return Blob::Missing;
    };
    if meta.file_type().is_symlink() {
        return match fs::read_link(&full) {
            Ok(target) => Blob::Bytes(target.to_string_lossy().into_owned().into_bytes()),
            Err(_) => Blob::Missing,
        };
    }
    if meta.is_dir() {
        return Blob::Directory;
    }
    if !meta.is_file() {
        return Blob::Missing;
    }
    if meta.len() > MAX_FILE_BYTES {
        return Blob::TooLarge(meta.len());
    }
    match fs::read(&full) {
        Ok(bytes) => Blob::Bytes(bytes),
        Err(_) => Blob::Missing,
    }
}

pub fn read_revision(repo: &Repo, rev: &str, path: &str) -> Blob {
    let spec = format!("{rev}:{path}");
    let size = repo
        .git_ok(["cat-file", "-s", &spec])
        .and_then(|out| String::from_utf8_lossy(&out).trim().parse::<u64>().ok());
    match size {
        None => Blob::Missing,
        Some(size) if size > MAX_FILE_BYTES => Blob::TooLarge(size),
        Some(_) => match repo.git_ok(["cat-file", "blob", &spec]) {
            Some(bytes) => Blob::Bytes(bytes),
            None => Blob::Directory,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "diff --git a/src/cache.rs b/src/cache.rs\nindex 111..222 100644\n--- a/src/cache.rs\n+++ b/src/cache.rs\n@@ -40,4 +40,5 @@ impl Cache {\n     fn get(key: Key) {\n \n-        fetch(key)\n+        cache.get(key)\n+            .unwrap_or_else(fetch)\n     }\n@@ -90,0 +92,2 @@\n+// tail\n+// more\n\\ No newline at end of file\n";

    #[test]
    fn parses_hunks_and_line_kinds() {
        let diff = parse_unified(SAMPLE);
        assert!(!diff.binary);
        assert_eq!(diff.hunks.len(), 2);
        let first = &diff.hunks[0];
        assert_eq!((first.old_start, first.old_len), (40, 4));
        assert_eq!((first.new_start, first.new_len), (40, 5));
        assert_eq!(first.section, "impl Cache {");
        let kinds: Vec<_> = first.lines.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [
                LineKind::Context,
                LineKind::Context,
                LineKind::Deletion,
                LineKind::Addition,
                LineKind::Addition,
                LineKind::Context
            ]
        );
        assert_eq!(first.lines[3].text, "        cache.get(key)");
        assert_eq!(first.header(), "@@ -40,4 +40,5 @@ impl Cache {");
    }

    #[test]
    fn pure_insertions_use_uniform_line_positions() {
        let diff = parse_unified(SAMPLE);
        let second = &diff.hunks[1];
        assert_eq!((second.old_start, second.old_len), (91, 0));
        assert_eq!((second.new_start, second.new_len), (92, 2));
        assert_eq!(second.lines.len(), 2);
        assert_eq!(second.header(), "@@ -90,0 +92,2 @@");
    }

    #[test]
    fn detects_binary_diffs() {
        let diff = parse_unified(
            "diff --git a/x.png b/x.png\nindex 1..2 100644\nBinary files a/x.png and b/x.png differ\n",
        );
        assert!(diff.binary);
        assert!(diff.hunks.is_empty());
    }

    #[test]
    fn content_lines_that_look_like_headers_stay_in_the_hunk() {
        let diff = parse_unified("@@ -1,2 +1,2 @@\n-@@ -9,9 +9,9 @@ fake\n+real\n context\n");
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.hunks[0].lines.len(), 3);
        assert_eq!(diff.hunks[0].lines[0].text, "@@ -9,9 +9,9 @@ fake");
    }
}
