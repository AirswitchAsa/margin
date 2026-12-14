use super::comment::{Comment, Side};
use super::session::Session;
use crate::git::Repo;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub schema_version: u32,
    pub active_session: Option<String>,
    pub next_session: u64,
    pub next_comment: u64,
    pub sessions: Vec<Session>,
    pub comments: Vec<Comment>,
}

impl Default for State {
    fn default() -> State {
        State {
            schema_version: SCHEMA_VERSION,
            active_session: None,
            next_session: 0,
            next_comment: 0,
            sessions: Vec::new(),
            comments: Vec::new(),
        }
    }
}

impl State {
    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn active(&self) -> Option<&Session> {
        self.session(self.active_session.as_deref()?)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiState {
    pub selected_file: Option<String>,
    pub source_mode: bool,
    pub cursor_side: Option<Side>,
    pub cursor_line: Option<u32>,
    pub all_files: bool,
    pub show_files: Option<bool>,
    pub show_comments: Option<bool>,
    pub file_panel_width: Option<u16>,
    pub comment_panel_width: Option<u16>,
    pub collapsed_dirs: Vec<String>,
    pub show_resolved: bool,
    /// Set only while they differ from the configuration.
    pub wrap: Option<bool>,
    pub split: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(repo: &Repo) -> Store {
        Store {
            dir: repo.git_dir.join("margin"),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    fn ui_path(&self) -> PathBuf {
        self.dir.join("ui-state.json")
    }

    fn ensure_dir(&self) -> Result<()> {
        match fs::create_dir(&self.dir) {
            Ok(()) => Ok(()),
            Err(err)
                if err.kind() == ErrorKind::AlreadyExists
                    && self.dir.symlink_metadata()?.is_dir() =>
            {
                Ok(())
            }
            Err(err) => bail!(
                "Cannot create review directory {}: {err}",
                self.dir.display()
            ),
        }
    }

    /// Reads the latest complete snapshot. Writers replace the file
    /// atomically, so no lock is needed here.
    pub fn load(&self) -> Result<State> {
        let path = self.state_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(State::default()),
            Err(err) => bail!("cannot read {}: {err}", path.display()),
        };
        let state: State = serde_json::from_slice(&bytes).with_context(|| {
            format!(
                "{} is malformed; Margin left it untouched. Repair it or move it aside to start fresh",
                path.display()
            )
        })?;
        if state.schema_version != SCHEMA_VERSION {
            bail!(
                "{} uses storage schema version {}, but this Margin supports version {SCHEMA_VERSION}; the file was left untouched",
                path.display(),
                state.schema_version
            );
        }
        Ok(state)
    }

    /// Locked read-modify-write. The closure always sees the latest persisted
    /// state; nothing is written when it fails or changes nothing.
    pub fn update<T>(&self, mutate: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        self.ensure_dir()?;
        let lock_path = self.dir.join("state.lock");
        if lock_path.is_symlink() {
            bail!(
                "Refusing to lock a symbolic link at {}",
                lock_path.display()
            );
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .with_context(|| format!("cannot open {}", lock_path.display()))?;
        lock.lock()
            .with_context(|| format!("cannot lock {}", lock_path.display()))?;
        let mut state = self.load()?;
        let before = state.clone();
        let result = mutate(&mut state)?;
        if state != before {
            let mut json = serde_json::to_vec_pretty(&state)?;
            json.push(b'\n');
            write_atomic(&self.state_path(), &json)?;
        }
        Ok(result)
    }

    pub fn load_ui(&self) -> Result<UiState> {
        match fs::read(self.ui_path()) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(UiState::default()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn save_ui(&self, ui: &UiState) -> Result<()> {
        self.ensure_dir()?;
        let mut json = serde_json::to_vec_pretty(ui)?;
        json.push(b'\n');
        write_atomic(&self.ui_path(), &json)
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = tempfile::Builder::new()
        .prefix("state.json.tmp-")
        .tempfile_in(path.parent().context("missing state directory")?)
        .with_context(|| format!("cannot create a temporary file for {}", path.display()))?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)
        .with_context(|| format!("cannot save {}", path.display()))?;
    Ok(())
}
