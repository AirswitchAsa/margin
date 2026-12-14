use super::{Repo, Scope, Target};
use anyhow::Result;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    TypeChanged,
}

impl Status {
    pub fn code(self) -> char {
        match self {
            Status::Modified => 'M',
            Status::Added => 'A',
            Status::Deleted => 'D',
            Status::Renamed => 'R',
            Status::Untracked => '?',
            Status::TypeChanged => 'T',
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: Status,
}

fn nul_separated(bytes: &[u8]) -> impl Iterator<Item = String> + '_ {
    bytes
        .split(|b| *b == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
}

pub fn parse_name_status(bytes: &[u8]) -> Vec<ChangedFile> {
    let mut tokens = nul_separated(bytes);
    let mut files = Vec::new();
    while let Some(code) = tokens.next() {
        let letter = code.chars().next().unwrap_or('M');
        if matches!(letter, 'R' | 'C') {
            let (Some(old), Some(new)) = (tokens.next(), tokens.next()) else {
                break;
            };
            files.push(if letter == 'R' {
                ChangedFile {
                    path: new,
                    old_path: Some(old),
                    status: Status::Renamed,
                }
            } else {
                ChangedFile {
                    path: new,
                    old_path: None,
                    status: Status::Added,
                }
            });
            continue;
        }
        let Some(path) = tokens.next() else { break };
        let status = match letter {
            'A' => Status::Added,
            'D' => Status::Deleted,
            'T' => Status::TypeChanged,
            _ => Status::Modified,
        };
        files.push(ChangedFile {
            path,
            old_path: None,
            status,
        });
    }
    files
}

pub fn renamed_path<'a>(
    path: &'a str,
    previous_source: Option<&'a str>,
    changed: &'a [ChangedFile],
) -> &'a str {
    // Git reports each rename relative to the base, even after several moves.
    let base = previous_source.unwrap_or(path);
    if let Some(file) = changed.iter().find(|f| f.old_path.as_deref() == Some(base)) {
        return &file.path;
    }
    if previous_source.is_some()
        && !changed
            .iter()
            .any(|f| f.path == path || (f.path == base && f.status == Status::Deleted))
    {
        return base;
    }
    path
}

pub fn changed_files(repo: &Repo, scope: &Scope) -> Result<Vec<ChangedFile>> {
    let mut args = vec!["diff", "--name-status", "-z", "-M", "--no-ext-diff"];
    args.push(&scope.base_tree);
    if let Target::Commit(oid) = &scope.target {
        args.push(oid);
    }
    args.push("--");
    let mut files = parse_name_status(&repo.git(&args)?);
    if scope.is_working_tree() {
        let known: BTreeSet<String> = files.iter().map(|f| f.path.clone()).collect();
        let untracked = repo.git(["ls-files", "--others", "--exclude-standard", "-z"])?;
        files.extend(
            nul_separated(&untracked)
                .filter(|path| !known.contains(path))
                .map(|path| ChangedFile {
                    path,
                    old_path: None,
                    status: Status::Untracked,
                }),
        );
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    Ok(files)
}

pub fn all_files(repo: &Repo, scope: &Scope) -> Result<Vec<String>> {
    let out = match &scope.target {
        Target::WorkingTree => repo.git([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])?,
        Target::Commit(oid) => repo.git(["ls-tree", "-r", "-z", "--name-only", oid])?,
    };
    let set: BTreeSet<String> = nul_separated(&out).collect();
    Ok(set.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_name_status_records() {
        let raw = b"M\0src/a.rs\0R087\0old name.rs\0new \xe5\x90\x8d.rs\0D\0gone.rs\0T\0link\0";
        let files = parse_name_status(raw);
        assert_eq!(files.len(), 4);
        assert_eq!(files[1].status, Status::Renamed);
        assert_eq!(files[1].old_path.as_deref(), Some("old name.rs"));
        assert_eq!(files[1].path, "new 名.rs");
        assert_eq!(files[2].status, Status::Deleted);
        assert_eq!(files[3].status, Status::TypeChanged);
    }
}
