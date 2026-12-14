use crate::config::KeyOverrides;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Context {
    Global,
    Files,
    Viewer,
    Comments,
    CommentEditor,
    Search,
    Dialog,
}

impl Context {
    pub const ALL: [Context; 7] = [
        Context::Global,
        Context::Files,
        Context::Viewer,
        Context::Comments,
        Context::CommentEditor,
        Context::Search,
        Context::Dialog,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Context::Global => "global",
            Context::Files => "files",
            Context::Viewer => "viewer",
            Context::Comments => "comments",
            Context::CommentEditor => "comment_editor",
            Context::Search => "search",
            Context::Dialog => "dialog",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Context::Global => "Global",
            Context::Files => "Files",
            Context::Viewer => "Viewer",
            Context::Comments => "Comments",
            Context::CommentEditor => "Comment editor",
            Context::Search => "Search",
            Context::Dialog => "Help and delete confirmation",
        }
    }

    /// Panel contexts fall back to global bindings; text input and dialogs
    /// do not, so typing never triggers a global shortcut.
    pub fn inherits_global(self) -> bool {
        matches!(self, Context::Files | Context::Viewer | Context::Comments)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    FocusNext,
    FocusPrevious,
    FocusFiles,
    FocusViewer,
    FocusComments,
    ToggleFiles,
    ToggleComments,
    OpenEditor,
    OpenProject,
    Refresh,
    Help,
    Quit,
    Cancel,
    MoveDown,
    MoveUp,
    PageDown,
    PageUp,
    Top,
    Bottom,
    Expand,
    Collapse,
    Select,
    ToggleScope,
    Search,
    AddComment,
    FileComment,
    ScrollLeft,
    ScrollRight,
    NextHunk,
    PreviousHunk,
    SelectRange,
    NextView,
    ToggleSource,
    ExpandContext,
    ToggleWrap,
    ToggleSplit,
    ToggleComment,
    ToggleAllComments,
    Newline,
    Jump,
    Reattach,
    Edit,
    Delete,
    ToggleResolution,
    ToggleResolved,
    Submit,
    Confirm,
    NextResult,
    PreviousResult,
}

pub struct DefaultBinding {
    pub context: Context,
    pub name: &'static str,
    pub action: Action,
    pub keys: &'static [&'static str],
    pub help: &'static str,
}

const fn bind(
    context: Context,
    name: &'static str,
    action: Action,
    keys: &'static [&'static str],
    help: &'static str,
) -> DefaultBinding {
    DefaultBinding {
        context,
        name,
        action,
        keys,
        help,
    }
}

use Action as A;
use Context as C;

pub const DEFAULTS: &[DefaultBinding] = &[
    bind(
        C::Global,
        "focus_next",
        A::FocusNext,
        &["right"],
        "Focus next panel",
    ),
    bind(
        C::Global,
        "focus_previous",
        A::FocusPrevious,
        &["left"],
        "Focus previous panel",
    ),
    bind(
        C::Global,
        "focus_files",
        A::FocusFiles,
        &["1"],
        "Focus Files",
    ),
    bind(
        C::Global,
        "focus_viewer",
        A::FocusViewer,
        &["2"],
        "Focus Viewer",
    ),
    bind(
        C::Global,
        "focus_comments",
        A::FocusComments,
        &["3"],
        "Focus Comments",
    ),
    bind(
        C::Global,
        "toggle_files",
        A::ToggleFiles,
        &["["],
        "Toggle Files panel",
    ),
    bind(
        C::Global,
        "toggle_comments",
        A::ToggleComments,
        &["]"],
        "Toggle Comments panel",
    ),
    bind(
        C::Global,
        "open_editor",
        A::OpenEditor,
        &["e"],
        "Open current file in editor",
    ),
    bind(
        C::Global,
        "open_project",
        A::OpenProject,
        &["shift+e"],
        "Open project root",
    ),
    bind(C::Global, "refresh", A::Refresh, &["r"], "Refresh"),
    bind(C::Global, "help", A::Help, &["?"], "Show help"),
    bind(C::Global, "quit", A::Quit, &["q", "ctrl+c"], "Quit"),
    bind(
        C::Global,
        "cancel",
        A::Cancel,
        &["esc"],
        "Clear selection, fold inline comments or clear the comment filter",
    ),
    bind(
        C::Files,
        "move_down",
        A::MoveDown,
        &["j", "down"],
        "Move down",
    ),
    bind(C::Files, "move_up", A::MoveUp, &["k", "up"], "Move up"),
    bind(
        C::Files,
        "expand",
        A::Expand,
        &[],
        "Expand folder or move to first child",
    ),
    bind(
        C::Files,
        "collapse",
        A::Collapse,
        &[],
        "Collapse folder or move to parent",
    ),
    bind(
        C::Files,
        "select",
        A::Select,
        &["enter"],
        "Open file or toggle folder",
    ),
    bind(
        C::Files,
        "toggle_scope",
        A::ToggleScope,
        &["tab"],
        "Cycle tabs",
    ),
    bind(C::Files, "search", A::Search, &["/"], "Search file paths"),
    bind(
        C::Files,
        "add_comment",
        A::FileComment,
        &["f"],
        "Comment on the selected file",
    ),
    bind(
        C::Files,
        "page_down",
        A::PageDown,
        &["ctrl+d", "pagedown"],
        "Half page down",
    ),
    bind(
        C::Files,
        "page_up",
        A::PageUp,
        &["ctrl+u", "pageup"],
        "Half page up",
    ),
    bind(C::Files, "top", A::Top, &["g", "home"], "Jump to first"),
    bind(
        C::Files,
        "bottom",
        A::Bottom,
        &["shift+g", "end"],
        "Jump to last",
    ),
    bind(
        C::Viewer,
        "move_down",
        A::MoveDown,
        &["j", "down"],
        "Move cursor down",
    ),
    bind(
        C::Viewer,
        "move_up",
        A::MoveUp,
        &["k", "up"],
        "Move cursor up",
    ),
    bind(
        C::Viewer,
        "scroll_left",
        A::ScrollLeft,
        &["alt+left"],
        "Scroll left or choose the old side in Split",
    ),
    bind(
        C::Viewer,
        "scroll_right",
        A::ScrollRight,
        &["alt+right"],
        "Scroll right or choose the new side in Split",
    ),
    bind(
        C::Viewer,
        "half_page_down",
        A::PageDown,
        &["ctrl+d", "pagedown"],
        "Half page down",
    ),
    bind(
        C::Viewer,
        "half_page_up",
        A::PageUp,
        &["ctrl+u", "pageup"],
        "Half page up",
    ),
    bind(
        C::Viewer,
        "top",
        A::Top,
        &["g", "home"],
        "Jump to beginning",
    ),
    bind(
        C::Viewer,
        "bottom",
        A::Bottom,
        &["shift+g", "end"],
        "Jump to end",
    ),
    bind(C::Viewer, "next_hunk", A::NextHunk, &["n"], "Next change"),
    bind(
        C::Viewer,
        "previous_hunk",
        A::PreviousHunk,
        &["shift+n"],
        "Previous change",
    ),
    bind(
        C::Viewer,
        "select_range",
        A::SelectRange,
        &["d"],
        "Toggle range selection",
    ),
    bind(
        C::Viewer,
        "add_comment",
        A::AddComment,
        &["f"],
        "Comment on code or edit a comment",
    ),
    bind(
        C::Viewer,
        "file_comment",
        A::FileComment,
        &["shift+f"],
        "Comment on the whole file",
    ),
    bind(C::Viewer, "next_view", A::NextView, &["tab"], "Cycle tabs"),
    bind(
        C::Viewer,
        "toggle_source",
        A::ToggleSource,
        &["s"],
        "Switch between Diff and File",
    ),
    bind(
        C::Viewer,
        "toggle_split",
        A::ToggleSplit,
        &["t"],
        "Switch between Split and Diff",
    ),
    bind(
        C::Viewer,
        "reattach",
        A::Reattach,
        &["m"],
        "Attach a comment after choosing Move in Comments",
    ),
    bind(C::Viewer, "search", A::Search, &["/"], "Search code"),
    bind(
        C::Viewer,
        "expand_context",
        A::ExpandContext,
        &["enter", "o"],
        "Expand hidden lines or toggle a comment",
    ),
    bind(
        C::Viewer,
        "toggle_comment",
        A::ToggleComment,
        &["z"],
        "Fold or expand comments on this line",
    ),
    bind(
        C::Viewer,
        "toggle_all_comments",
        A::ToggleAllComments,
        &["shift+z"],
        "Fold or expand all comments in this file",
    ),
    bind(
        C::Viewer,
        "toggle_resolution",
        A::ToggleResolution,
        &["x"],
        "Resolve or reopen the comment here",
    ),
    bind(
        C::Viewer,
        "delete",
        A::Delete,
        &["shift+d"],
        "Delete the comment here",
    ),
    bind(
        C::Viewer,
        "toggle_wrap",
        A::ToggleWrap,
        &["w"],
        "Toggle line wrapping",
    ),
    bind(
        C::Comments,
        "move_down",
        A::MoveDown,
        &["j", "down"],
        "Select next comment",
    ),
    bind(
        C::Comments,
        "move_up",
        A::MoveUp,
        &["k", "up"],
        "Select previous comment",
    ),
    bind(
        C::Comments,
        "jump",
        A::Jump,
        &["enter"],
        "Jump to comment and focus Viewer",
    ),
    bind(
        C::Comments,
        "edit",
        A::Edit,
        &["f"],
        "Edit selected comment",
    ),
    bind(
        C::Comments,
        "delete",
        A::Delete,
        &["shift+d"],
        "Delete selected comment",
    ),
    bind(
        C::Comments,
        "toggle_resolution",
        A::ToggleResolution,
        &["x"],
        "Resolve or reopen",
    ),
    bind(
        C::Comments,
        "toggle_resolved",
        A::ToggleResolved,
        &["a"],
        "Show or hide resolved comments",
    ),
    bind(
        C::Comments,
        "reattach",
        A::Reattach,
        &["m"],
        "Move the selected comment to a new location",
    ),
    bind(C::Comments, "search", A::Search, &["/"], "Search comments"),
    bind(
        C::CommentEditor,
        "submit",
        A::Submit,
        &["enter", "ctrl+s"],
        "Save comment",
    ),
    bind(
        C::CommentEditor,
        "newline",
        A::Newline,
        &["alt+enter", "shift+enter", "ctrl+j"],
        "Start a new line",
    ),
    bind(
        C::CommentEditor,
        "cancel",
        A::Cancel,
        &["esc", "ctrl+c"],
        "Discard draft",
    ),
    bind(
        C::Search,
        "confirm",
        A::Confirm,
        &["enter"],
        "Next match, open file or keep filter",
    ),
    bind(
        C::Search,
        "cancel",
        A::Cancel,
        &["esc", "ctrl+c"],
        "Close and clear the search",
    ),
    bind(
        C::Search,
        "next_result",
        A::NextResult,
        &["down", "ctrl+n"],
        "Next result",
    ),
    bind(
        C::Search,
        "previous_result",
        A::PreviousResult,
        &["up", "ctrl+p"],
        "Previous result",
    ),
    bind(C::Dialog, "confirm", A::Confirm, &["y", "enter"], "Confirm"),
    bind(
        C::Dialog,
        "cancel",
        A::Cancel,
        &["esc", "n", "q", "ctrl+c"],
        "Close or cancel",
    ),
    bind(
        C::Dialog,
        "move_down",
        A::MoveDown,
        &["j", "down"],
        "Scroll down",
    ),
    bind(C::Dialog, "move_up", A::MoveUp, &["k", "up"], "Scroll up"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub code: KeyCode,
    pub mods: KeyModifiers,
}

impl Key {
    pub fn parse(text: &str) -> Result<Key, String> {
        let invalid = || format!("invalid key \"{text}\"");
        let (prefix, name) = if text == "+" {
            ("", "+")
        } else if let Some(prefix) = text.strip_suffix("++") {
            (prefix, "+")
        } else {
            text.rsplit_once('+').unwrap_or(("", text))
        };
        let mut mods = KeyModifiers::NONE;
        for part in prefix.split('+').filter(|part| !part.is_empty()) {
            mods |= match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => KeyModifiers::CONTROL,
                "alt" | "option" | "meta" => KeyModifiers::ALT,
                "shift" => KeyModifiers::SHIFT,
                _ => return Err(invalid()),
            };
        }
        let mut chars = name.chars();
        let code = match (chars.next(), chars.next()) {
            (None, _) => return Err(invalid()),
            (Some(c), None) => KeyCode::Char(c),
            _ => match name.to_ascii_lowercase().as_str() {
                "enter" | "return" => KeyCode::Enter,
                "esc" | "escape" => KeyCode::Esc,
                "tab" => KeyCode::Tab,
                "backtab" => KeyCode::BackTab,
                "space" => KeyCode::Char(' '),
                "backspace" => KeyCode::Backspace,
                "delete" | "del" => KeyCode::Delete,
                "up" => KeyCode::Up,
                "down" => KeyCode::Down,
                "left" => KeyCode::Left,
                "right" => KeyCode::Right,
                "home" => KeyCode::Home,
                "end" => KeyCode::End,
                "pageup" => KeyCode::PageUp,
                "pagedown" => KeyCode::PageDown,
                other => match other.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                    Some(n) if (1..=12).contains(&n) => KeyCode::F(n),
                    _ => return Err(invalid()),
                },
            },
        };
        if mods.contains(KeyModifiers::SHIFT)
            && matches!(code, KeyCode::Char(c) if !c.is_alphabetic())
        {
            return Err(format!(
                "invalid key \"{text}\": write the shifted character itself instead of shift+symbol"
            ));
        }
        Ok(Key { code, mods }.normalized())
    }

    pub fn from_event(event: KeyEvent) -> Key {
        Key {
            code: event.code,
            mods: event.modifiers
                & (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT),
        }
        .normalized()
    }

    /// Folds Shift into the character so `shift+g` and `G` are one key no
    /// matter how the terminal reports them.
    fn normalized(mut self) -> Key {
        let shift = self.mods.contains(KeyModifiers::SHIFT);
        match self.code {
            KeyCode::Char(c) => {
                if shift && c.is_alphabetic() {
                    self.code = KeyCode::Char(c.to_uppercase().next().unwrap_or(c));
                }
                self.mods.remove(KeyModifiers::SHIFT);
            }
            KeyCode::Tab if shift => {
                self.code = KeyCode::BackTab;
                self.mods.remove(KeyModifiers::SHIFT);
            }
            KeyCode::BackTab => self.mods.remove(KeyModifiers::SHIFT),
            _ => {}
        }
        self
    }

    pub fn label(&self) -> String {
        let mut out = String::new();
        for (flag, name) in [
            (KeyModifiers::CONTROL, "ctrl+"),
            (KeyModifiers::ALT, "alt+"),
            (KeyModifiers::SHIFT, "shift+"),
        ] {
            if self.mods.contains(flag) {
                out.push_str(name);
            }
        }
        match self.code {
            KeyCode::Char(' ') => out.push_str("space"),
            KeyCode::Char(c) => out.push(c),
            KeyCode::Enter => out.push_str("enter"),
            KeyCode::Esc => out.push_str("esc"),
            KeyCode::Tab => out.push_str("tab"),
            KeyCode::BackTab => out.push_str("shift+tab"),
            KeyCode::Backspace => out.push_str("backspace"),
            KeyCode::Delete => out.push_str("delete"),
            KeyCode::Up => out.push_str("up"),
            KeyCode::Down => out.push_str("down"),
            KeyCode::Left => out.push_str("left"),
            KeyCode::Right => out.push_str("right"),
            KeyCode::Home => out.push_str("home"),
            KeyCode::End => out.push_str("end"),
            KeyCode::PageUp => out.push_str("page up"),
            KeyCode::PageDown => out.push_str("page down"),
            KeyCode::F(n) => out.push_str(&format!("f{n}")),
            _ => out.push('?'),
        }
        out
    }
}

pub struct Binding {
    pub context: Context,
    pub name: &'static str,
    pub action: Action,
    pub keys: Vec<Key>,
    pub help: &'static str,
}

pub struct KeyMap {
    bindings: Vec<Binding>,
    lookup: HashMap<(Context, Key), Action>,
}

impl KeyMap {
    /// Builds the effective keymap. Every problem in the overrides is
    /// collected so the user sees all diagnostics at once.
    pub fn new(overrides: &KeyOverrides) -> Result<KeyMap, Vec<String>> {
        let mut errors = Vec::new();
        for (context, actions) in overrides {
            let Some(known) = Context::ALL.iter().find(|c| c.name() == context) else {
                errors.push(format!("keybindings.{context}: unknown context"));
                continue;
            };
            for action in actions.keys() {
                if !DEFAULTS
                    .iter()
                    .any(|d| d.context == *known && d.name == action)
                {
                    errors.push(format!("keybindings.{context}.{action}: unknown action"));
                }
            }
        }
        let mut bindings = Vec::new();
        let mut lookup: HashMap<(Context, Key), Action> = HashMap::new();
        let mut owners: HashMap<(Context, Key), &'static str> = HashMap::new();
        for default in DEFAULTS {
            let custom = overrides
                .get(default.context.name())
                .and_then(|actions| actions.get(default.name));
            let texts: Vec<&str> = match custom {
                Some(keys) => keys.iter().map(String::as_str).collect(),
                None => default.keys.to_vec(),
            };
            let mut keys = Vec::new();
            for text in texts {
                let key = match Key::parse(text) {
                    Ok(key) => key,
                    Err(err) => {
                        errors.push(format!(
                            "keybindings.{}.{}: {err}",
                            default.context.name(),
                            default.name
                        ));
                        continue;
                    }
                };
                match owners.insert((default.context, key), default.name) {
                    Some(other) if other != default.name => errors.push(format!(
                        "keybindings.{}: \"{}\" is bound to both {other} and {}; set one of them to another key or to []",
                        default.context.name(),
                        key.label(),
                        default.name
                    )),
                    _ => {}
                }
                lookup.insert((default.context, key), default.action);
                keys.push(key);
            }
            bindings.push(Binding {
                context: default.context,
                name: default.name,
                action: default.action,
                keys,
                help: default.help,
            });
        }
        if errors.is_empty() {
            Ok(KeyMap { bindings, lookup })
        } else {
            Err(errors)
        }
    }

    pub fn resolve(&self, context: Context, key: Key) -> Option<Action> {
        self.lookup.get(&(context, key)).copied().or_else(|| {
            context
                .inherits_global()
                .then(|| self.lookup.get(&(Context::Global, key)).copied())
                .flatten()
        })
    }

    pub fn bindings(&self, context: Context) -> impl Iterator<Item = &Binding> {
        self.bindings.iter().filter(move |b| b.context == context)
    }

    /// Label of the first key bound to `action` in `context`, for hints.
    pub fn hint(&self, context: Context, action: Action) -> Option<String> {
        let find = |source: Context| {
            self.bindings(source)
                .find(|b| b.action == action)
                .and_then(|b| {
                    b.keys
                        .iter()
                        .find(|key| self.resolve(context, **key) == Some(action))
                })
                .map(Key::label)
        };
        find(context).or_else(|| context.inherits_global().then(|| find(Context::Global))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        Key::parse(text).unwrap()
    }

    fn overrides(context: &str, entries: &[(&str, &[&str])]) -> KeyOverrides {
        let actions = entries
            .iter()
            .map(|(name, keys)| {
                (
                    name.to_string(),
                    keys.iter().map(|k| k.to_string()).collect(),
                )
            })
            .collect();
        KeyOverrides::from([(context.to_owned(), actions)])
    }

    #[test]
    fn parses_and_normalizes_keys() {
        assert_eq!(key("shift+e"), key("E"));
        assert_eq!(key("shift+tab").code, KeyCode::BackTab);
        assert_eq!(key("ctrl+s").mods, KeyModifiers::CONTROL);
        assert_eq!(key("+").code, KeyCode::Char('+'));
        assert_eq!(
            key("ctrl++"),
            Key {
                code: KeyCode::Char('+'),
                mods: KeyModifiers::CONTROL
            }
        );
        assert_eq!(key("Space").code, KeyCode::Char(' '));
        assert!(Key::parse("hyper+x").is_err());
        assert!(Key::parse("shift+/").is_err());
        assert!(Key::parse("").is_err());
    }

    #[test]
    fn terminal_events_match_configured_keys() {
        let shifted = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
        assert_eq!(Key::from_event(shifted), key("shift+g"));
        let question = KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT);
        assert_eq!(Key::from_event(question), key("?"));
        let backtab = KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT);
        assert_eq!(Key::from_event(backtab), key("shift+tab"));
    }

    #[test]
    fn context_bindings_take_precedence_over_global() {
        let map = KeyMap::new(&KeyOverrides::new()).unwrap();
        assert_eq!(
            map.resolve(Context::Viewer, key("j")),
            Some(Action::MoveDown)
        );
        assert_eq!(map.resolve(Context::Viewer, key("q")), Some(Action::Quit));
        assert_eq!(map.resolve(Context::Comments, key("f")), Some(Action::Edit));
        assert_eq!(
            map.resolve(Context::Files, key("f")),
            Some(Action::FileComment)
        );
        assert_eq!(map.resolve(Context::CommentEditor, key("q")), None);
        assert_eq!(map.resolve(Context::Search, key("e")), None);
    }

    #[test]
    fn overrides_replace_defaults_and_empty_lists_disable() {
        let map = KeyMap::new(&overrides(
            "viewer",
            &[("next_hunk", &["]", "ctrl+j"]), ("toggle_wrap", &[])],
        ))
        .unwrap();
        assert_eq!(
            map.resolve(Context::Viewer, key("]")),
            Some(Action::NextHunk)
        );
        assert_eq!(
            map.resolve(Context::Viewer, key("ctrl+j")),
            Some(Action::NextHunk)
        );
        assert_eq!(map.hint(Context::Viewer, Action::ToggleComments), None);
        assert_eq!(map.resolve(Context::Viewer, key("n")), None);
        assert_eq!(map.resolve(Context::Viewer, key("w")), None);
        assert_eq!(
            map.hint(Context::Viewer, Action::NextHunk).as_deref(),
            Some("]")
        );
    }

    #[test]
    fn diagnostics_cover_unknown_names_bad_keys_and_conflicts() {
        let mut bad = overrides(
            "viewer",
            &[("fly", &["f"]), ("search", &["nope+x"]), ("top", &["j"])],
        );
        bad.insert("sidebar".to_owned(), Default::default());
        let errors = KeyMap::new(&bad).err().unwrap();
        let has = |needle: &str| errors.iter().any(|e| e.contains(needle));
        assert!(has("keybindings.sidebar: unknown context"));
        assert!(has("keybindings.viewer.fly: unknown action"));
        assert!(has("keybindings.viewer.search: invalid key \"nope+x\""));
        assert!(has("\"j\" is bound to both move_down and top"));
    }
}
