# Configuration reference

Margin reads `$XDG_CONFIG_HOME/margin/config.toml`, falling back to
`~/.config/margin/config.toml`, on both macOS and Linux. The file is optional
and only needs the values you want to change. Unknown sections or options,
wrong types and invalid keybindings are reported at startup and Margin does not
start until they are fixed.

## `[ui]`

| Option | Default | Meaning |
|---|---|---|
| `theme` | `"auto"` | A built-in theme or the name of a file in `themes/` |
| `file_panel_width` | about 20% | Width of the Files panel in columns |
| `comment_panel_width` | about 25% | Width of the Comments panel in columns |
| `show_files` | `true` | Show the Files panel |
| `show_comments` | `true` | Show the Comments panel |
| `line_numbers` | `true` | Show line numbers in the viewer |
| `wrap_lines` | `true` | Wrap long lines instead of scrolling horizontally |
| `mouse` | `true` | Enable mouse support |
| `inline_comments` | `true` | Show comments between the code lines they refer to. When `false`, the viewer only marks commented lines and comments are read in the panel. |

Side panels collapse when the viewer would have fewer than 40 columns. Below
55 columns the focused panel fills the screen. The inline editor temporarily
brings the viewer forward. Margin remembers changes to panel visibility, panel
widths, wrapping and Split per worktree. Values that match this file are
cleared from the saved preferences.

## `[diff]`

| Option | Default | Meaning |
|---|---|---|
| `context_lines` | `3` | Unchanged lines shown around each hunk |
| `intraline_highlighting` | `true` | Mark the changed words within a modified line |
| `split` | `false` | Show diffs side by side. Needs 60 columns in the viewer; narrower, the unified diff is shown. |

## `[editor]`

```toml
[editor]
file = ["zed", "{file}:{line}"]
directory = ["zed", "{directory}"]
terminal = false
```

| Option | Meaning |
|---|---|
| `file` | Command for opening the current file (`e`) |
| `directory` | Command for opening the project root (`E`) |
| `terminal` | `true` if the editor runs in the terminal. Margin then suspends itself, waits for the editor to exit, and refreshes. Default `false`. |

Commands are argument arrays and are executed directly, never through a shell.
Placeholders are replaced inside each argument:

| Placeholder | Value |
|---|---|
| `{file}` | Absolute path of the file |
| `{line}` | One-based line number |
| `{column}` | One-based column, currently always `1` |
| `{directory}` | Absolute path of the project root |

For VS Code, use the following settings.

```toml
[editor]
file = ["code", "-g", "{file}:{line}"]
directory = ["code", "{directory}"]
```

For Neovim, let Margin hand over the terminal.

```toml
[editor]
file = ["nvim", "+{line}", "{file}"]
directory = ["nvim", "{directory}"]
terminal = true
```

To open the project folder somewhere else, set `directory` on its own, for
example `directory = ["open", "{directory}"]` for Finder.

For each missing command, Margin tries `$VISUAL`, then `$EDITOR`. It knows
the line syntax of `vi`, `vim`, `nvim`, `nano`, `emacs`, `micro`, `kak`, `hx`,
`helix`, `code`, `code-insiders`, `codium`, `cursor`, `windsurf`, `zed` and `subl`; other editors receive
only the file path and are assumed to run in the terminal. With no editor at
all, `e` reports a configuration error and `E` opens the project folder in the
file manager (`open` on macOS, `xdg-open` on Linux).

Editing always targets the working tree. When the cursor is on a removed line,
the nearest current line is opened and Margin says so. When a historical scope
shows different content, Margin requests line 1 in the working file. The file
must exist in the working tree.

## `[keybindings.<context>]`

Each context maps action names to lists of keys. A list replaces the default
keys for that action, several keys may map to one action, and an empty list
disables it:

```toml
[keybindings.viewer]
next_hunk = ["]", "ctrl+j"]
previous_hunk = ["["]
toggle_wrap = []

[keybindings.global]
toggle_files = ["ctrl+b"]
toggle_comments = []
```

Key syntax: a character (`j`, `G`, `/`, `?`), or a named key (`enter`, `esc`,
`tab`, `space`, `backspace`, `delete`, `up`, `down`, `left`, `right`, `home`,
`end`, `pageup`, `pagedown`, `f1`–`f12`), optionally prefixed with `ctrl+`,
`alt+` or `shift+`. `shift+e` and `E` are the same key. For shifted symbols
write the symbol itself (`?`, not `shift+/`).

Panel contexts (`files`, `viewer`, `comments`) fall back to `global` for keys
they do not bind, and their own bindings win. Text-input and dialog contexts do
not fall back, so typing never triggers a shortcut. Binding one key to two
actions in the same context is an error; rebind or disable one of them.

### `global`

| Action | Default | |
|---|---|---|
| `focus_next` | `right` | Focus the panel to the right, reopening it if hidden |
| `focus_previous` | `left` | Focus the panel to the left, reopening it if hidden |
| `focus_files` | `1` | Focus Files (reopens it if hidden) |
| `focus_viewer` | `2` | Focus Viewer |
| `focus_comments` | `3` | Focus Comments (reopens it if hidden) |
| `toggle_files` | `[` | Toggle Files panel |
| `toggle_comments` | `]` | Toggle Comments panel |
| `open_editor` | `e` | Open current file in editor |
| `open_project` | `shift+e` | Open the project root in the editor or file manager |
| `refresh` | `r` | Refresh |
| `help` | `?` | Show help |
| `quit` | `q`, `ctrl+c` | Quit |
| `cancel` | `esc` | Cancel selection, search or filter, or fold inline comments at the cursor |

### `files`

| Action | Default | |
|---|---|---|
| `move_down` | `j`, `down` | Move down |
| `move_up` | `k`, `up` | Move up |
| `expand` | unbound | Expand folder or move to first child |
| `collapse` | unbound | Collapse folder or move to parent |
| `select` | `enter` | Open file in Viewer or toggle folder |
| `toggle_scope` | `tab` | Cycle tabs (Changes / All) |
| `search` | `/` | Fuzzy file search |
| `add_comment` | `f` | Comment on the selected file |
| `page_down` | `ctrl+d`, `pagedown` | Half page down |
| `page_up` | `ctrl+u`, `pageup` | Half page up |
| `top` | `g`, `home` | Jump to first |
| `bottom` | `shift+g`, `end` | Jump to last |

### `viewer`

| Action | Default | |
|---|---|---|
| `move_down` | `j`, `down` | Move cursor down |
| `move_up` | `k`, `up` | Move cursor up |
| `scroll_left` | `alt+left` | Scroll left or choose the old side in Split |
| `scroll_right` | `alt+right` | Scroll right or choose the new side in Split |
| `half_page_down` | `ctrl+d`, `pagedown` | Half page down |
| `half_page_up` | `ctrl+u`, `pageup` | Half page up |
| `top` | `g`, `home` | Jump to beginning |
| `bottom` | `shift+g`, `end` | Jump to end |
| `next_hunk` | `n` | Next change |
| `previous_hunk` | `shift+n` | Previous change |
| `select_range` | `d` | Toggle range selection |
| `add_comment` | `f` | Comment on the line or selection; on a comment, edit it |
| `file_comment` | `shift+f` | Comment on the whole file |
| `reattach` | `m` | Attach the comment here after starting a move in Comments |
| `next_view` | `tab` | Cycle tabs (available Diff / Split / File views) |
| `toggle_source` | `s` | Switch between Diff and File |
| `toggle_split` | `t` | Switch between Split and Diff |
| `search` | `/` | Search code |
| `expand_context` | `enter`, `o` | Expand hidden lines or toggle a comment |
| `toggle_comment` | `z` | Fold or expand the comments on this line |
| `toggle_all_comments` | `shift+z` | Fold or expand every comment in the file |
| `toggle_resolution` | `x` | Resolve or reopen the comment here |
| `delete` | `shift+d` | Delete the comment here (asks first) |
| `toggle_wrap` | `w` | Toggle line wrapping |

### `comments`

| Action | Default | |
|---|---|---|
| `move_down` | `j`, `down` | Select next comment |
| `move_up` | `k`, `up` | Select previous comment |
| `jump` | `enter` | Jump to comment and focus Viewer |
| `reattach` | `m` | Start moving the selected comment. Press `esc` to cancel |
| `edit` | `f` | Edit selected comment |
| `delete` | `shift+d` | Delete selected comment (asks first) |
| `toggle_resolution` | `x` | Resolve or reopen |
| `toggle_resolved` | `a` | Show or hide resolved comments |
| `search` | `/` | Search comments |

### `comment_editor`

| Action | Default | |
|---|---|---|
| `submit` | `enter`, `ctrl+s` | Save comment |
| `newline` | `alt+enter`, `shift+enter`, `ctrl+j` | Start a new line |
| `cancel` | `esc`, `ctrl+c` | Discard draft |

`shift+enter` only works in terminals that report it as a distinct key.

### `search`

| Action | Default | |
|---|---|---|
| `confirm` | `enter` | Next match in a file; open the chosen file; keep the comment filter |
| `cancel` | `esc`, `ctrl+c` | Close and clear the search |
| `next_result` | `down`, `ctrl+n` | Next result |
| `previous_result` | `up`, `ctrl+p` | Previous result |

### `dialog`

Used by the delete confirmation and the help screen.

| Action | Default | |
|---|---|---|
| `confirm` | `y`, `enter` | Confirm |
| `cancel` | `esc`, `n`, `q`, `ctrl+c` | Close or cancel |
| `move_down` | `j`, `down` | Scroll down |
| `move_up` | `k`, `up` | Scroll up |

## Themes

Built-in themes:

| Name | |
|---|---|
| `auto` | Default. Use `sora` on a light terminal and `yozora` on a dark one. If the terminal does not answer within 200 ms, use `yozora`. Fall back to `terminal` on 16-colour terminals. |
| `terminal` | Keep the terminal background and ANSI syntax colours. Use the reported foreground and background to shade the interface. Without a reply, omit shading. |
| `sora`, `washi`, `sakura`, `fuji`, `ruri` | Light palettes |
| `yozora`, `sumi`, `hisui`, `shinonome`, `yamabuki` | Dark palettes |

`dark` is an alias for `sumi` and `light` for `washi`.

Each palette is derived from eight seed colours (paper, ink, accent, progress,
secondary, add, remove, keyword). Borders, muted text, selection and the diff
tints are blends of those seeds, which keeps the tints restrained on every
palette.

Palette themes use 24-bit colour when `COLORTERM` is `truecolor` or `24bit`, or
`TERM` includes `direct`.
Otherwise they are mapped to the 256-colour palette, or, on terminals without
it, to the sixteen ANSI colours with background tints dropped.

### Custom themes

A custom theme is `themes/<name>.toml` next to `config.toml`, selected with
`theme = "<name>"`. It starts from a built-in `base` (default `terminal`) and
overrides individual tokens, written as dotted keys or nested tables:

```toml
base = "sumi"

focus = "#ffcc66"
"comment.marker" = "cyan"

[diff.added]
background = "#14261a"

[syntax]
keyword = "#c7b5d9"
```

Colours are `#rrggbb`, a 256-colour index (`0`–`255`), an ANSI name (`black`,
`red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `gray`, `darkgray`,
`bright-red`, … `bright-white`) or `default` for the terminal's own colour.

| Token | Used for |
|---|---|
| `background`, `foreground` | Base colours |
| `muted` | Line numbers, secondary text |
| `border` | Separators |
| `focus` | Focused panel title, cursor bar |
| `selection` | Background of active tabs, selected rows and ranges |
| `cursor` | Background of the cursor, inline editor and key hints |
| `surface` | Background of the header, footer, comment blocks and folded lines |
| `hover` | Background under the pointer |
| `diff.added.background`, `diff.deleted.background` | Diff line tints |
| `diff.added.foreground`, `diff.deleted.foreground` | Diff signs and line numbers |
| `diff.added.emphasis`, `diff.deleted.emphasis` | Changed words within a line |
| `comment.marker` | Gutter marker and comment counts |
| `comment.selected` | Marker and id of the selected comment |
| `comment.resolved` | Resolved comments |
| `comment.outdated` | Outdated tag |
| `status.success`, `status.warning`, `status.error` | Status line and file status letters |
| `search.match` | Background of search matches |
| `syntax.text`, `syntax.comment`, `syntax.keyword`, `syntax.punctuation`, `syntax.constant`, `syntax.function`, `syntax.type`, `syntax.string`, `syntax.invalid` | Syntax highlighting |
