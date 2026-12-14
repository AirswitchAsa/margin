#![allow(dead_code)]

use margin::action::KeyMap;
use margin::app::{App, Loader};
use margin::config::Config;
use margin::git::{Repo, ScopeSpec};
use margin::tui::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

pub struct Fixture {
    _dir: TempDir,
    pub root: PathBuf,
}

pub fn git_in(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

impl Fixture {
    /// An empty repository without any commit.
    pub fn empty() -> Fixture {
        let dir = TempDir::new().expect("temp dir");
        let root = dir
            .path()
            .canonicalize()
            .expect("canonical path")
            .join("project");
        std::fs::create_dir(&root).unwrap();
        git_in(&root, &["init", "-q", "-b", "main"]);
        Fixture { _dir: dir, root }
    }

    /// A repository with one commit holding a few source files.
    pub fn new() -> Fixture {
        let fixture = Fixture::empty();
        fixture.write("README.md", "# Project\n\nA test project.\n");
        fixture.write("src/lib.rs", &numbered("lib", 40));
        fixture.write(
            "src/cache.rs",
            "pub struct Cache;\n\nimpl Cache {\n    pub fn get(&self, key: u32) -> u32 {\n        fetch(key)\n    }\n}\n\nfn fetch(key: u32) -> u32 {\n    key\n}\n",
        );
        fixture.write("src/old.rs", "pub fn old() {}\n");
        fixture.commit("initial");
        fixture
    }

    /// `new()` plus working-tree changes: a modification, an untracked file
    /// and a deletion.
    pub fn with_changes() -> Fixture {
        let fixture = Fixture::new();
        let cache = fixture.read("src/cache.rs").replace(
            "        fetch(key)\n",
            "        self.lookup(key)\n            .unwrap_or_else(|| fetch(key))\n",
        );
        fixture.write("src/cache.rs", &cache);
        fixture.write("src/client.rs", "pub fn connect() {}\n");
        fixture.remove("src/old.rs");
        fixture
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.path(relative)).unwrap()
    }

    pub fn remove(&self, relative: &str) {
        std::fs::remove_file(self.path(relative)).unwrap();
    }

    pub fn git(&self, args: &[&str]) -> String {
        git_in(&self.root, args)
    }

    pub fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    pub fn repo(&self) -> Repo {
        Repo::discover(&self.root).expect("repository")
    }

    pub fn margin(&self, args: &[&str]) -> Output {
        margin_in(&self.root, args)
    }

    pub fn app(&self) -> App {
        self.app_with(Config::default(), None, false)
    }

    pub fn app_with(&self, config: Config, scope: Option<&str>, source: bool) -> App {
        let repo = self.repo();
        let spec = ScopeSpec::parse(scope).unwrap();
        let keymap = KeyMap::new(&config.keybindings).expect("valid keybindings");
        let loader = Loader::inline(&repo, &spec, config.diff.context_lines);
        let theme = Theme::builtin(&config.ui.theme).expect("built-in theme");
        App::new(repo, config, theme, keymap, &spec, source, loader).expect("app")
    }
}

pub fn numbered(prefix: &str, count: usize) -> String {
    (1..=count)
        .map(|n| format!("pub fn {prefix}_{n}() -> u32 {{ {n} }}\n"))
        .collect()
}

pub fn margin_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_margin"))
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("XDG_CONFIG_HOME", dir.join("no-config"))
        .output()
        .expect("margin runs")
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("utf-8 stdout")
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Renders the application at the given size and returns the screen rows.
pub fn screen(app: &mut App, width: u16, height: u16) -> Vec<String> {
    let area = Rect::new(0, 0, width, height);
    app.prepare(area);
    let mut buffer = Buffer::empty(area);
    margin::tui::draw(app, &mut buffer);
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

pub fn buffer(app: &mut App, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    app.prepare(area);
    let mut buffer = Buffer::empty(area);
    margin::tui::draw(app, &mut buffer);
    buffer
}

pub fn press(app: &mut App, keys: &[&str]) {
    for text in keys {
        let key = margin::action::Key::parse(text).expect("valid key");
        app.handle_key(crossterm::event::KeyEvent::new(key.code, key.mods));
    }
}

/// Types text into a prompt; a newline is entered the way the comment
/// editor expects, with Alt+Enter.
pub fn type_text(app: &mut App, text: &str) {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for c in text.chars() {
        let event = if c == '\n' {
            KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT)
        } else {
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
        };
        app.handle_key(event);
    }
}

/// Adds a comment through the interface at the viewer cursor.
pub fn comment(app: &mut App, body: &str) {
    press(app, &["c"]);
    type_text(app, body);
    press(app, &["enter"]);
}

pub fn find<'a>(rows: &'a [String], needle: &str) -> &'a str {
    rows.iter()
        .find(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no row contains {needle:?} in:\n{}", rows.join("\n")))
}

pub fn has(rows: &[String], needle: &str) -> bool {
    rows.iter().any(|row| row.contains(needle))
}
