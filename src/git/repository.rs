use anyhow::{Result, anyhow, bail};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

#[derive(Clone, Debug)]
pub struct Repo {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

fn run<I, S>(cwd: &Path, args: I) -> Result<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    Command::new("git")
        .current_dir(cwd)
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "core.quotepath=off",
        ])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_EXTERNAL_DIFF")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| {
            if err.kind() == ErrorKind::NotFound {
                anyhow!("git executable not found; install Git and make sure it is on PATH")
            } else {
                anyhow!("failed to run git: {err}")
            }
        })
}

fn stderr_line(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("git failed")
        .trim()
        .trim_start_matches("fatal: ")
        .to_owned()
}

impl Repo {
    pub fn discover(cwd: &Path) -> Result<Repo> {
        let output = run(
            cwd,
            [
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--absolute-git-dir",
                "--git-common-dir",
            ],
        )?;
        if !output.status.success() {
            bail!(
                "{} is not inside a Git worktree ({})",
                cwd.display(),
                stderr_line(&output)
            );
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut lines = text.lines().map(PathBuf::from);
        match (lines.next(), lines.next(), lines.next()) {
            (Some(root), Some(git_dir), Some(common_dir)) => Ok(Repo {
                root,
                git_dir,
                common_dir,
            }),
            _ => bail!("unexpected output from git rev-parse"),
        }
    }

    pub fn git<I, S>(&self, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let output = run(&self.root, args)?;
        if !output.status.success() {
            bail!("{}", stderr_line(&output));
        }
        Ok(output.stdout)
    }

    pub fn git_ok<I, S>(&self, args: I) -> Option<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let output = run(&self.root, args).ok()?;
        output.status.success().then_some(output.stdout)
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.display().to_string())
    }

    pub fn commit(&self, rev: &str) -> Option<String> {
        if rev.starts_with('-') {
            return None;
        }
        let out = self.git_ok([
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{rev}^{{commit}}"),
        ])?;
        let oid = String::from_utf8_lossy(&out).trim().to_owned();
        (!oid.is_empty()).then_some(oid)
    }

    pub fn empty_tree(&self) -> Result<String> {
        let out = self.git(["hash-object", "-t", "tree", "/dev/null"])?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    pub fn blob_oid(&self, rev: &str, path: &str) -> Option<String> {
        let out = self.git_ok([
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{rev}:{path}"),
        ])?;
        Some(String::from_utf8_lossy(&out).trim().to_owned())
    }
}
