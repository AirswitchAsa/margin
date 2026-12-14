# Margin

> Code review, in the margins.

Margin is a minimal, local-first terminal workspace for reviewing code and
leaving feedback for coding agents. Browse a diff or the whole tree, attach
comments to lines, ranges or files, and let any agent pick them up through a
plain CLI.

```text
 margin / project                                                    HEAD → working tree · 3 changed · 2 open
──────────────────────────────────────────────────────────────────────────────────────────────────────────────
 Changes  All         │ src/cache.rs                           Diff  Split  File  │ Comments           2 open
                      │                                                           │
 ▾ src                │         @@ -2,7 +2,8 @@ pub struct Cache;                 │ c_01 src/cache.rs:5
▌    cache.rs     M 2 │  4  4       pub fn get(&self, key: u32) {                 │ Why the fallback?
     client.rs      ? │  5    -         fetch(key)                                │
     old.rs         D │▌    5 +         self.lookup(key)                        ● │ c_02 src/cache.rs:6
                      │       ▎ ▾ c_01  line 5                                    │ Explain this chain.
                      │       ▎   Why the fallback?                               │
                      │     6 +             .unwrap_or_else(..)                 ● │
                      │       ▎ ▸ c_02  Explain this chain.                       │
                      │  6  7       }                                             │
──────────────────────────────────────────────────────────────────────────────────────────────────────────────
  c  Comment   v  Select   z  Fold   Z  Fold all   s  Show file   t  Split   /  Search   ?  Help   q  Quit
```

## Workflow

1. An agent changes code in a repository.
2. Run `margin` in that worktree and read the changes.
3. Press `f` on a line (or `d` to select a range first) and write a comment.
   Comments are saved the moment you submit them.
4. Tell the agent to read the feedback. It runs `margin comments`.
5. The agent addresses the feedback and runs `margin resolve <id>`.
6. Reopen Margin to review the result. Comments follow their code when it
   moves. Margin keeps comments whose code disappears and marks them outdated.

No agent integration is required beyond the CLI. See
[docs/agents.md](docs/agents.md) for instructions you can give an agent.

## Install

Margin runs on macOS and Linux. The Nix package includes Git. Other installs
need Git on `PATH`.

```sh
cargo install --locked --path .  # from a checkout with Rust 1.91 or newer
nix run .                        # with Nix flakes
```

Tagged releases publish prebuilt binaries for macOS and Linux (x86_64 and
arm64) on the GitHub releases page.

## Usage

```sh
margin                  # working tree relative to HEAD (staged, unstaged, untracked)
margin main...HEAD      # changes from the merge base of main and HEAD to HEAD
margin HEAD~1..HEAD     # changes from the previous commit to HEAD
margin --source         # start with all files, showing whole files

margin comments         # open comments as Markdown, for agents
margin comments --format json [--all] [--file PATH] [--session ID]
margin resolve c_01 c_02
margin reopen c_01
margin status [--format json]
margin sessions [--format json]
```

Run it from any directory inside a worktree. Each review scope has its own
session, so comments on `main...HEAD` never mix with working-tree comments.
The CLI contract and output formats are documented in
[docs/cli.md](docs/cli.md).

### Keys

Press `?` inside Margin for the full list, generated from your configuration.

| Where | Key | Action |
|---|---|---|
| Anywhere | `←` / `→` | Focus the panel to the left / right, reopening it if hidden |
| | `1` `2` `3` | Focus Files / Viewer / Comments |
| | `[` `]` | Toggle Files / Comments panel |
| | `e` | Open the current file in your editor |
| | `E` | Open the project root in your editor, or the file manager if none is set |
| | `r` `?` `q` | Refresh, help, quit |
| Files | `j` `k` | Move (previews the file) |
| | `enter` | Open file in Viewer or toggle folder |
| | `tab` | Cycle tabs (Changes / All) |
| | `/` | Search file paths and press `enter` to focus the match in Viewer |
| | `f` | Comment on the selected file |
| Viewer | `j` `k` `ctrl+d` `ctrl+u` `g` `G` | Move the cursor |
| | `n` `N` | Next / previous change |
| | `tab` | Cycle tabs (available Diff / Split / File views) |
| | `s` | Switch between the diff and the whole file |
| | `t` | Toggle the side-by-side diff; `alt+left` / `alt+right` move between its sides |
| | `d` | Start or cancel a range selection |
| | `esc` | Clear the selection or fold expanded comments at the cursor |
| | `f` / `F` | Comment on the line or range / on the file |
| | `enter` | Expand hidden lines or toggle a comment |
| | `z` / `Z` | Fold or expand the comments on this line / in the file |
| | `f` `x` `D` | On a comment: edit, resolve or reopen, delete (asks first) |
| | `/` | Search visible code. Use `up` and `down` to step through matching lines, `esc` to clear |
| | `w` | Toggle line wrapping (`alt+left` / `alt+right` scroll when it is off) |
| Comments | `j` `k` | Select a comment and show its source |
| | `enter` | Jump to it and focus the viewer |
| | `f` `D` `x` | Edit, delete (asks first), resolve or reopen |
| | `m` | Move a comment, then press `m` in Viewer to attach it |
| | `a` | Show or hide resolved comments |
| | `/` | Filter comments; `esc` clears the filter |
| Writing | `enter` | Save the comment |
| | `alt+enter` `ctrl+j` | New line (`shift+enter` where the terminal reports it) |
| | `esc` | Discard |

Comments appear between the code lines they refer to, and you write them in the
same place. Open comments start expanded. Resolved comments fold to one row
in the viewer. Press `a` in Comments to include them in the list, then `x`
to reopen one.

Margin follows renames reported by Git, including several moves before a
commit. When two copies of the same code match equally well, the comment
stays visible in Comments as **outdated**. To reconnect it, select it there
and press `m`. Navigate to the right file and line, optionally select a range
with `d`, then press `m` in Viewer. Press `esc` to cancel. A file comment
moves to the whole file. Moving keeps the comment ID, text and resolution.

**Diff** shows only what changed in the review scope, with removed lines and a
few lines of context. **Split** puts the old version on the left and the new
one on the right. It needs both versions and 60 columns in the viewer. When the
viewer gets narrower, Margin shows Diff until Split fits again. **File** shows
the whole file at the review target, or the base version for deleted files.
Unchanged files only have the File view.

In Files, `M` means modified, `A` added, `D` deleted, `R` renamed, `T` a change
of file type and `?` untracked. A number beside a file counts open comments.

Click to focus and select. Click an inline comment to fold or expand it. Drag
over code to select a range, drag a separator to resize a panel, or scroll
over any panel.

## Configuration

Margin works without configuration. Settings live in
`$XDG_CONFIG_HOME/margin/config.toml` (default `~/.config/margin/config.toml`)
on both macOS and Linux:

```toml
[ui]
theme = "sumi"

[editor]
file = ["zed", "{file}:{line}"]
directory = ["zed", "{directory}"]

[keybindings.viewer]
next_hunk = ["n", "ctrl+n"]
```

Without an `[editor]` section Margin uses `$VISUAL` or `$EDITOR`. Every option,
keybinding and theme token is listed in
[docs/configuration.md](docs/configuration.md).

### Themes

The default `auto` theme paints a soft paper background. It picks `sora` for a
light terminal and `yozora` for a dark one or when the terminal does not report
its background. On 16-colour terminals it uses `terminal`, which keeps the
terminal’s own background. You can also choose `terminal` explicitly.

The ten paper palettes each use eight seed colours.

`sora` `washi` `sakura` `fuji` `ruri` · `yozora` `sumi` `hisui` `shinonome` `yamabuki`

Custom themes are TOML files in `~/.config/margin/themes/`.

## Where your comments live

Review data is stored inside the worktree's Git metadata directory, usually
`.git/margin/`. Margin never writes to the working tree, the index, refs,
`.gitignore` or `.git/info/exclude`, so `git status` is unaffected.

The data is local and per worktree. Linked worktrees keep separate reviews,
nothing is synchronized anywhere, and deleting the repository or removing a
linked worktree deletes its review data.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release && python3 scripts/pty-smoke.py target/release/margin
nix build
```

Known deviations from the 0.1 specification and remaining limitations are
recorded in [docs/deviations.md](docs/deviations.md).

## License

MIT
