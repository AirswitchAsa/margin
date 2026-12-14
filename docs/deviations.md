# Deviations and limitations in 0.1

Where this implementation differs from the 0.1 specification, and what it does
not do yet. Section numbers refer to the specification.

## Deviations

**Markdown comment text is block-quoted (§13.3).** The specification's example
shows comment text as plain paragraphs and also asks that arbitrary text cannot
corrupt the output structure. A comment containing `## [c_99] …` would forge a
heading if printed plainly, so bodies are emitted as `>` quotes, code as
indented blocks, and control characters are replaced.

**Dependencies (§3).** The recommended list is followed except: file locking
uses `std::fs::File::lock` (stable since Rust 1.89) instead of `fs4`; the
comment editor is a small built-in text area instead of `edtui`; `anyhow` is
used for error context, `sha2` for content hashes and `terminal-colorsaurus`
for reading the terminal's colours.

**Collapsed, not expanded, directories are persisted (§14.3).** Directories
start expanded, so `ui-state.json` stores the ones the user collapsed. The
information is equivalent.

**Panel widths (§4.2, §15).** Unset widths follow the terminal (about 20% and
25%). A width set in `config.toml` is used until a panel is resized with the
mouse; after that the remembered width in `ui-state.json` wins. Panel
visibility works the same way.

**Comments are read and written inline (§7.2, §7.4, §11.6).** The
specification asks for a gutter marker with an optional compact preview, a
separate multiline editor, and `enter` for a new line with `ctrl+s` to submit.
After hands-on use the design changed: comments are rows between the code
lines, unfolded while open and folded to one row once resolved, and the editor
is a row in the same place. `enter` saves, as in a chat box, and `alt+enter`,
`ctrl+j` or `shift+enter` start a new line; `ctrl+s` still saves. `shift+enter`
only works in terminals that report it distinctly. Setting
`inline_comments = false` restores the marker-only viewer.

**Side-by-side diff (§6.2, §25).** Listed as out of scope for 0.1 and added on
request: `t` or the Split tab pairs removed lines with the lines that replace
them. It needs 60 columns in the viewer and a file with both an old and a new
version; otherwise the unified diff is shown.

**Search (§11.4).** In the viewer `enter` moves to the next match and the
prompt stays open; `esc` closes it and clears the highlights. `n` / `N` only
step through changes.

**Lines wrap by default (§15).** `wrap_lines` defaults to `true`.

**The terminal theme asks the terminal for its colours (§16).** With the
default theme Margin queries the terminal's background and foreground once at
startup (OSC 10/11, through `terminal-colorsaurus`) to shade bars, hover and
diff tints. Terminals that do not answer within 200 ms get the flat
sixteen-colour look.

**Extra default bindings (§11).** Beyond the specified tables: `enter` / `o`
unfold hidden lines, `z` / `Z` fold comments, `t` toggles the side-by-side
diff, `w` toggles wrapping, `C` and Files `c` create file comments, `x` and `d`
act on the comment under the viewer cursor, and paging and `g` / `G` work in
Files. Moving the Files cursor previews the file; `enter` additionally focuses
the viewer.

**Single-revision scopes are rejected.** Only the three forms in §9.1 are
accepted; `margin main` is an error rather than a guess.

**`SPEC.md` is not in the repository (§18).** The specification was supplied
out of band and was not transcribed, to avoid shipping an inexact copy.

## Limitations

- **Signals.** The terminal is restored on normal exit, on errors and on
  panics. `SIGTERM` and `SIGHUP` are not intercepted, so killing the process
  can leave the terminal in raw mode (`reset` fixes it). Review data is safe
  either way because every change is written immediately.
- **Reattaching anchors.** An outdated comment cannot be re-pointed at new code
  from the interface. Delete it and comment again, or edit the code back.
- **Comments that have no line on screen.** Comments on removed lines are
  shown in the diff but not in the whole-file view, and comments inside folded
  lines are counted on the fold instead of shown. Outdated comments have no
  position, so they appear only in the Comments panel.
- **Fold state is not saved.** Which comments were folded by hand is forgotten
  when Margin exits.
- **Relocation is textual.** A comment is relocated only when its exact lines
  are found once, or when surrounding context singles out one of several
  copies. Anything else is marked outdated rather than guessed. Trailing
  whitespace is ignored; other edits to the selected lines outdate the anchor.
- **Renames** are followed when Git reports them for the review scope. A file
  renamed and heavily rewritten may be reported as a delete and an add, which
  outdates its comments.
- **File watching** covers the whole worktree, including ignored directories;
  events are debounced and each refresh is cheap. On Linux a very large tree
  can exceed the inotify watch limit, in which case Margin says so and `r`
  refreshes manually.
- **Startup** runs the first Git scan before the first frame. On an 11,000-file
  repository this took about half a second; later refreshes run in the
  background.
- **Display limits.** Files over 4 MiB or 200,000 lines, binary files, files
  that are not UTF-8, and submodules show a placeholder. Syntax highlighting is
  skipped above 768 KiB or when a line exceeds 4,000 bytes, and stops after 1.5
  seconds of work on one file.
- **File names that are not UTF-8** are shown with replacement characters and
  cannot be opened.
- **Performance** targets in §21 were checked informally (first frame in about
  180 ms on a small repository, release build, Apple silicon) but not
  benchmarked systematically.
- **Platform testing.** The automated tests and the pseudo-terminal smoke test
  are run locally on macOS. They passed on Linux in CI up to commit 4015971;
  the CI workflow has since been removed, so Linux is no longer checked
  automatically. Hands-on testing across terminal emulators has not been done.
- **Windows** is not supported.
