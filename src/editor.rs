use crate::config::EditorConfig;
use anyhow::{Result, anyhow, bail};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorCommand {
    pub argv: Vec<String>,
    pub terminal: bool,
}

pub struct Target<'a> {
    pub file: Option<&'a Path>,
    pub line: u32,
    pub column: u32,
    pub directory: &'a Path,
}

/// Replaces placeholders inside each argument. Arguments are never joined
/// or passed through a shell.
pub fn substitute(template: &[String], target: &Target<'_>) -> Vec<String> {
    let file = target
        .file
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    template
        .iter()
        .map(|arg| {
            arg.replace("{file}", &file)
                .replace("{line}", &target.line.max(1).to_string())
                .replace("{column}", &target.column.max(1).to_string())
                .replace("{directory}", &target.directory.display().to_string())
        })
        .collect()
}

const SYSTEM_OPENER: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

struct Templates {
    file: Vec<String>,
    directory: Vec<String>,
    terminal: bool,
}

fn from_environment(value: &str) -> Option<Templates> {
    let words: Vec<String> = value.split_whitespace().map(str::to_owned).collect();
    let program = Path::new(words.first()?)
        .file_name()?
        .to_string_lossy()
        .into_owned();
    let (position, terminal): (&[&str], bool) = match program.as_str() {
        "vi" | "vim" | "nvim" | "nano" | "emacs" | "micro" | "kak" => {
            (&["+{line}", "{file}"], true)
        }
        "hx" | "helix" => (&["{file}:{line}"], true),
        "code" | "code-insiders" | "codium" | "cursor" | "windsurf" => {
            (&["-g", "{file}:{line}"], false)
        }
        "zed" | "subl" => (&["{file}:{line}"], false),
        _ => (&["{file}"], true),
    };
    let with = |extra: &[&str]| {
        let mut argv = words.clone();
        argv.extend(extra.iter().map(|s| s.to_string()));
        argv
    };
    Some(Templates {
        file: with(position),
        directory: with(&["{directory}"]),
        terminal,
    })
}

fn templates(config: &EditorConfig, env: &dyn Fn(&str) -> Option<String>, file: bool) -> Templates {
    let fallback = ["VISUAL", "EDITOR"]
        .iter()
        .filter_map(|name| env(name))
        .find_map(|value| from_environment(&value));
    let configured = if file {
        config.file.is_some()
    } else {
        config.directory.is_some()
    };
    Templates {
        file: config
            .file
            .clone()
            .or_else(|| fallback.as_ref().map(|t| t.file.clone()))
            .unwrap_or_default(),
        directory: config
            .directory
            .clone()
            .or_else(|| fallback.as_ref().map(|t| t.directory.clone()))
            .unwrap_or_default(),
        terminal: config.terminal.unwrap_or(match (&fallback, configured) {
            (Some(fallback), false) => fallback.terminal,
            _ => false,
        }),
    }
}

/// Builds the command for opening a file (when `target.file` is set) or the
/// project root.
pub fn command(
    config: &EditorConfig,
    env: &dyn Fn(&str) -> Option<String>,
    target: &Target<'_>,
) -> Result<EditorCommand> {
    let templates = templates(config, env, target.file.is_some());
    let template = if target.file.is_some() {
        templates.file
    } else {
        templates.directory
    };
    if template.is_empty() && target.file.is_none() {
        // Without an editor the project still opens in the file manager.
        return Ok(EditorCommand {
            argv: substitute(
                &[SYSTEM_OPENER.to_owned(), "{directory}".to_owned()],
                target,
            ),
            terminal: false,
        });
    }
    if template.is_empty() {
        bail!("No editor configured: set [editor] in config.toml, or $VISUAL / $EDITOR");
    }
    Ok(EditorCommand {
        argv: substitute(&template, target),
        terminal: templates.terminal,
    })
}

fn process(command: &EditorCommand, directory: &Path) -> Command {
    let mut process = Command::new(&command.argv[0]);
    process.args(&command.argv[1..]).current_dir(directory);
    process
}

fn launch_error(command: &EditorCommand, err: std::io::Error) -> anyhow::Error {
    anyhow!("Could not launch {}: {err}", command.argv[0])
}

/// Starts a GUI editor without waiting for it. A helper thread reaps the
/// child so it never lingers as a zombie.
pub fn spawn_detached(command: &EditorCommand, directory: &Path) -> Result<()> {
    let mut child = process(command, directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| launch_error(command, err))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Runs a terminal editor with inherited streams and waits for it to exit.
pub fn run_blocking(command: &EditorCommand, directory: &Path) -> Result<ExitStatus> {
    process(command, directory)
        .status()
        .map_err(|err| launch_error(command, err))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn target<'a>(file: Option<&'a Path>) -> Target<'a> {
        Target {
            file,
            line: 42,
            column: 0,
            directory: Path::new("/work/my project"),
        }
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn substitutes_every_placeholder_without_splitting_arguments() {
        let file = Path::new("/work/my project/src/a b.rs");
        let argv = substitute(
            &strings(&["ed", "--goto", "{file}:{line}:{column}", "{directory}"]),
            &target(Some(file)),
        );
        assert_eq!(
            argv,
            [
                "ed",
                "--goto",
                "/work/my project/src/a b.rs:42:1",
                "/work/my project"
            ]
        );
    }

    #[test]
    fn configured_editor_wins_over_environment() {
        let config = EditorConfig {
            file: Some(strings(&["zed", "{file}:{line}"])),
            directory: Some(strings(&["zed", "{directory}"])),
            terminal: None,
        };
        let env = |_: &str| Some("nvim".to_owned());
        let file = Path::new("/work/x.rs");
        let cmd = command(&config, &env, &target(Some(file))).unwrap();
        assert_eq!(cmd.argv, ["zed", "/work/x.rs:42"]);
        assert!(!cmd.terminal);
        let dir = command(&config, &env, &target(None)).unwrap();
        assert_eq!(dir.argv, ["zed", "/work/my project"]);
    }

    #[test]
    fn falls_back_to_visual_then_editor() {
        let env = |name: &str| match name {
            "VISUAL" => None,
            "EDITOR" => Some("nvim -u NONE".to_owned()),
            _ => None,
        };
        let file = Path::new("/work/x.rs");
        let cmd = command(&EditorConfig::default(), &env, &target(Some(file))).unwrap();
        assert_eq!(cmd.argv, ["nvim", "-u", "NONE", "+42", "/work/x.rs"]);
        assert!(cmd.terminal);
        let config = EditorConfig {
            directory: Some(strings(&["open", "{directory}"])),
            ..Default::default()
        };
        assert!(
            command(&config, &env, &target(Some(file)))
                .unwrap()
                .terminal
        );
        assert!(!command(&config, &env, &target(None)).unwrap().terminal);
        let gui = |name: &str| (name == "VISUAL").then(|| "code".to_owned());
        let cmd = command(&EditorConfig::default(), &gui, &target(Some(file))).unwrap();
        assert_eq!(cmd.argv, ["code", "-g", "/work/x.rs:42"]);
        assert!(!cmd.terminal);
    }

    #[test]
    fn without_an_editor_files_fail_and_the_project_opens_in_the_file_manager() {
        let file = Path::new("/work/x.rs");
        let err = command(&EditorConfig::default(), &no_env, &target(Some(file))).unwrap_err();
        assert!(err.to_string().contains("No editor configured"));
        let cmd = command(&EditorConfig::default(), &no_env, &target(None)).unwrap();
        assert_eq!(cmd.argv, [SYSTEM_OPENER, "/work/my project"]);
        assert!(!cmd.terminal);
    }
}
