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
used for error context and `sha2` for content hashes.

**Collapsed, not expanded, directories are persisted (§14.3).** Directories
start expanded, so `ui-state.json` stores the ones the user collapsed. The
information is equivalent.

**Panel widths (§4.2, §15).** Unset widths follow the terminal (about 20% and
25%). A width set in `config.toml` is used until a panel is resized with the
mouse; after that the remembered width in `ui-state.json` wins. Panel
visibility works the same way.

**Extra default bindings (§11).** Beyond the specified tables: `o` / `enter`
expand folded context, `w` toggles wrapping, `C` and Files `c` create file
comments, paging and `g` / `G` work in Files, and `n` / `N` step through search
matches while a search is active. Moving the Files cursor previews the file;
`enter` additionally focuses the viewer.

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
- **Old-side comments in Source mode.** Comments on removed lines have a gutter
  marker only in Diff mode; they always appear in the Comments panel.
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
- **`ctrl+enter`** submits only in terminals that report it distinctly;
  `ctrl+s` always works, and `alt+enter` works in most terminals.
- **Performance** targets in §21 were checked informally (first frame in about
  180 ms on a small repository, release build, Apple silicon) but not
  benchmarked systematically.
- **Platform testing.** The automated tests and the pseudo-terminal smoke test
  were run locally on macOS, and CI runs both on macOS and Linux. Hands-on
  testing across terminal emulators has not been done.
- **Windows** is not supported.
