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
for reading the terminal's colours. `tempfile` creates exclusive temporary
files for atomic saves. The locked `notify` dependency requires Rust 1.91.

**Collapsed, not expanded, directories are persisted (§14.3).** Directories
start expanded, so `ui-state.json` stores the ones the user collapsed. The
information is equivalent.

**Panel widths (§4.2, §15).** Unset widths follow the terminal (about 20% and
25%). A width set in `config.toml` is used until a panel is resized with the
mouse; after that the remembered width in `ui-state.json` wins. Panel
visibility works the same way. Settings that match the configuration are
omitted on the next save. Below 55 columns, opening the comment editor brings
the viewer forward until the draft closes.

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

**Search (§11.4).** Viewer search covers visible code, skipping folded lines.
`enter` and `down` advance to the next matching line. `up` goes back and
`esc` closes the prompt and clears highlights. `n` and `N` step through changes.
File search opens the match in Viewer. Comment search keeps the filter on
`enter` until you clear it with `esc`.

**Lines wrap by default (§15).** `wrap_lines` defaults to `true`.

**Automatic paper theme (§16).** The default changed from `terminal` to
`auto` to keep contrast and shading consistent across terminal colour schemes.
Margin asks for terminal colours once at startup (OSC 10/11, through
`terminal-colorsaurus`). Like Convex, it chooses `sora` for a light background
and `yozora` for a dark background or no reply within 200 ms. On 16-colour
terminals it keeps the native colours. Explicit `terminal` still uses the
terminal background, with shading only when the terminal answers.

**Drafts and refresh.** Margin defers source refresh while a draft is open,
then rescans after save or discard. A concurrent change to the same comment
text blocks a stale edit or deletion. The unsaved draft remains in memory.

**Reattaching comments.** In Comments, `m` starts a move. In Viewer, `m`
attaches the comment to the current line, selection or whole file. `esc`
cancels the move. An explicit move replaces the active attachment. Margin
keeps the first attachment in local storage and retains the comment ID,
body, creation time and resolution.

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
- **Comments that have no line on screen.** Comments on removed lines are
  shown in the diff. File view shows comments for the version on screen.
  Comments inside folded lines are counted on the fold. Outdated comments
  have no position, so they appear only in the Comments panel.
- **Fold state is not saved.** Which comments were folded by hand is forgotten
  when Margin exits.
- **Automatic relocation.** Margin compares the selected lines, nearby
  context and up to three enclosing lines inferred from indentation. It
  accepts a uniform indentation change with supporting context and ignores
  trailing whitespace. This is a heuristic across languages. Rewritten code
  and equally strong matches are marked outdated. A line number alone no
  longer breaks a tie. Use `m` to choose the intended target.
- **Renames.** Margin remembers how Git maps each renamed file to its path
  at the review base, so file and range comments follow successive renames
  and reversals. When Git reports a deletion and an addition separately,
  or a rename was already lost by an earlier release, use `m` to reconnect
  the comment.
- **File watching** covers the whole worktree, including ignored directories;
  events are debounced. On Linux a very large tree can exceed the inotify
  watch limit, in which case Margin says so and `r` refreshes manually.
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
