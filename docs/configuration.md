# Configuration reference

Margin reads `$XDG_CONFIG_HOME/margin/config.toml`, falling back to
`~/.config/margin/config.toml`, on both macOS and Linux. The file is optional
and only needs the values you want to change. Unknown sections or options,
wrong types and invalid keybindings are reported at startup and Margin does not
start until they are fixed.

## `[ui]`

| Option | Default | Meaning |
|---|---|---|
| `theme` | `"terminal"` | A built-in theme or the name of a file in `themes/` |
| `file_panel_width` | about 20% | Width of the Files panel in columns |
| `comment_panel_width` | about 25% | Width of the Comments panel in columns |
| `show_files` | `true` | Show the Files panel |
| `show_comments` | `true` | Show the Comments panel |
| `line_numbers` | `true` | Show line numbers in the viewer |
| `wrap_lines` | `true` | Wrap long lines instead of scrolling horizontally |
| `mouse` | `true` | Enable mouse support |
| `inline_comments` | `true` | Show comments between the code lines they refer to. When `false`, the viewer only marks commented lines and comments are read in the panel. |

The viewer always gets the remaining width and keeps at least 40 columns: on
narrow terminals the side panels collapse, the unfocused one first. Panel
visibility, panel widths, wrapping and the side-by-side diff changed while
Margin is running are remembered per worktree and take precedence over this
file.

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

Examples:

```toml
file = ["code", "-g", "{file}:{line}"]       # VS Code
directory = ["code", "{directory}"]

file = ["nvim", "+{line}", "{file}"]         # Neovim
directory = ["nvim", "{directory}"]
terminal = true
```

To open the project folder somewhere else, set `directory` on its own, for
example `directory = ["open", "{directory}"]` for Finder.

Without `file` or `directory`, Margin uses `$VISUAL`, then `$EDITOR`. It knows
the line syntax of `vi`, `vim`, `nvim`, `nano`, `emacs`, `micro`, `kak`, `hx`,
`helix`, `code`, `code-insiders`, `codium`, `cursor`, `windsurf`, `zed` and `subl`; other editors receive
only the file path and are assumed to run in the terminal. With no editor at
all, `e` reports a configuration error and `E` opens the project folder in the
file manager (`open` on macOS, `xdg-open` on Linux).

Editing always targets the working tree. When the cursor is on a removed line,
the nearest current line is opened and Margin says so. When a historical scope
shows content that differs from the working-tree file, the file is opened
without a line position. A file that does not exist in the working tree cannot
be opened.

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
| `focus_next` | `tab` | Focus next panel |
| `focus_previous` | `shift+tab` | Focus previous panel |
| `focus_files` | `1` | Focus Files (reopens it if hidden) |
| `focus_viewer` | `2` | Focus Viewer |
| `focus_comments` | `3` | Focus Comments (reopens it if hidden) |
| `toggle_files` | `[` | Toggle Files panel |
| `toggle_comments` | `]` | Toggle Comments panel |
| `open_editor` | `e` | Open current file in editor |
| `open_project` | `shift+e` | Open the project folder in the editor or file manager |
| `refresh` | `r` | Refresh |
| `help` | `?` | Show help |
| `quit` | `q`, `ctrl+c` | Quit |
| `cancel` | `esc` | Cancel selection, search or filter |

### `files`

| Action | Default | |
|---|---|---|
| `move_down` | `j`, `down` | Move down |
| `move_up` | `k`, `up` | Move up |
| `expand` | `l`, `right` | Expand directory |
| `collapse` | `h`, `left` | Collapse directory, or go to the parent |
| `select` | `enter` | Open the file and focus the viewer; toggle a directory |
| `toggle_scope` | `f` | Toggle Changes / All Files |
| `search` | `/` | Fuzzy file search |
| `add_comment` | `c` | Comment on the selected file |
| `page_down` | `ctrl+d`, `pagedown` | Page down |
| `page_up` | `ctrl+u`, `pageup` | Page up |
| `top` | `g`, `home` | Jump to first |
| `bottom` | `shift+g`, `end` | Jump to last |

### `viewer`

| Action | Default | |
|---|---|---|
| `move_down` | `j`, `down` | Move cursor down |
| `move_up` | `k`, `up` | Move cursor up |
| `scroll_left` | `h`, `left` | Scroll left; side by side, move to the old side |
| `scroll_right` | `l`, `right` | Scroll right; side by side, move to the new side |
| `half_page_down` | `ctrl+d`, `pagedown` | Half page down |
| `half_page_up` | `ctrl+u`, `pageup` | Half page up |
| `top` | `g`, `home` | Jump to beginning |
| `bottom` | `shift+g`, `end` | Jump to end |
| `next_hunk` | `n` | Next change |
| `previous_hunk` | `shift+n` | Previous change |
| `select_range` | `v` | Toggle range selection |
| `add_comment` | `c` | Comment on the line or selection; on a comment, edit it |
| `file_comment` | `shift+c` | Comment on the whole file |
| `toggle_source` | `s` | Switch between the changes and the whole file |
| `toggle_split` | `t` | Toggle side-by-side diff |
| `search` | `/` | Search code |
| `expand_context` | `enter`, `o` | Unfold hidden lines; on a comment, fold or unfold it |
| `toggle_comment` | `z` | Fold or unfold the comments on this line |
| `toggle_all_comments` | `shift+z` | Fold or unfold every comment in the file |
| `toggle_resolution` | `x` | Resolve or reopen the comment here |
| `delete` | `d` | Delete the comment here (asks first) |
| `toggle_wrap` | `w` | Toggle line wrapping |

### `comments`

| Action | Default | |
|---|---|---|
| `move_down` | `j`, `down` | Select next comment |
| `move_up` | `k`, `up` | Select previous comment |
| `jump` | `enter` | Jump to comment and focus Viewer |
| `edit` | `c` | Edit selected comment |
| `delete` | `d` | Delete selected comment (asks first) |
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
| `terminal` | Default. Text in the terminal's sixteen colours on its own background. Margin asks the terminal for its background and foreground and blends the quiet shades for bars, hover and diff tints from them; a terminal that does not answer gets no shading. |
| `sora`, `washi`, `sakura`, `fuji`, `ruri` | Light palettes |
| `yozora`, `sumi`, `hisui`, `shinonome`, `yamabuki` | Dark palettes |

`dark` is an alias for `sumi` and `light` for `washi`.

Each palette is derived from eight seed colours (paper, ink, accent, progress,
secondary, add, remove, keyword). Borders, muted text, selection and the diff
tints are blends of those seeds, which keeps the tints restrained on every
palette.

Palette themes use 24-bit colour when `COLORTERM` is `truecolor` or `24bit`.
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
| `selection` | Background of selected rows and ranges |
| `cursor` | Background of the cursor line |
| `surface` | Background of the header, footer, comment blocks and folded lines |
| `hover` | Background under the pointer, of active tabs and of key hints |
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
