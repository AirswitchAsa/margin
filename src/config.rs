use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub type KeyOverrides = BTreeMap<String, BTreeMap<String, Vec<String>>>;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub ui: UiConfig,
    pub diff: DiffConfig,
    pub editor: EditorConfig,
    pub keybindings: KeyOverrides,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    pub theme: String,
    /// Columns. Unset means roughly 20% of the terminal width.
    pub file_panel_width: Option<u16>,
    /// Columns. Unset means roughly 25% of the terminal width.
    pub comment_panel_width: Option<u16>,
    pub show_files: bool,
    pub show_comments: bool,
    pub line_numbers: bool,
    pub wrap_lines: bool,
    pub mouse: bool,
    pub inline_comments: bool,
}

impl Default for UiConfig {
    fn default() -> UiConfig {
        UiConfig {
            theme: "terminal".to_owned(),
            file_panel_width: None,
            comment_panel_width: None,
            show_files: true,
            show_comments: true,
            line_numbers: true,
            wrap_lines: true,
            mouse: true,
            inline_comments: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DiffConfig {
    pub context_lines: u32,
    pub intraline_highlighting: bool,
    /// Show diffs side by side when the viewer is wide enough.
    pub split: bool,
}

impl Default for DiffConfig {
    fn default() -> DiffConfig {
        DiffConfig {
            context_lines: 3,
            intraline_highlighting: true,
            split: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EditorConfig {
    pub file: Option<Vec<String>>,
    pub directory: Option<Vec<String>>,
    pub terminal: Option<bool>,
}

/// `$XDG_CONFIG_HOME/margin`, falling back to `~/.config/margin` on both
/// macOS and Linux.
pub fn config_dir() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let base = xdg.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("margin"))
}

impl Config {
    pub fn parse(text: &str) -> Result<Config> {
        Ok(toml::from_str(text)?)
    }

    pub fn load() -> Result<Config> {
        let Some(path) = config_dir().map(|dir| dir.join("config.toml")) else {
            return Ok(Config::default());
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Config::parse(&text)
                .with_context(|| format!("invalid configuration in {}", path.display())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(err) => Err(err).with_context(|| format!("cannot read {}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_configuration_is_all_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn partial_configuration_merges_with_defaults() {
        let config = Config::parse(
            "[ui]\ntheme = \"sumi\"\nfile_panel_width = 28\n\n[diff]\ncontext_lines = 5\n\n[editor]\nfile = [\"zed\", \"{file}:{line}\"]\n\n[keybindings.viewer]\nnext_hunk = [\"]\"]\n",
        )
        .unwrap();
        assert_eq!(config.ui.theme, "sumi");
        assert_eq!(config.ui.file_panel_width, Some(28));
        assert!(config.ui.mouse && config.ui.line_numbers && config.ui.wrap_lines);
        assert_eq!(config.diff.context_lines, 5);
        assert!(config.diff.intraline_highlighting);
        assert_eq!(config.editor.terminal, None);
        assert_eq!(config.keybindings["viewer"]["next_hunk"], ["]"]);
    }

    #[test]
    fn unknown_fields_are_reported() {
        let err = Config::parse("[ui]\ncolour = true\n").unwrap_err();
        assert!(format!("{err:#}").contains("colour"));
    }
}
