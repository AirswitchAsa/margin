# Margin

> Code review, in the margins.

Margin is a minimal, local-first terminal workspace for reviewing code and
leaving feedback for coding agents. Browse a diff or the whole tree, attach
comments to lines, ranges or files, and let any agent pick them up through a
plain CLI.

```text
 margin / project                               HEAD → working tree · 3 files · 2 open
──────────────────────────────────────────────────────────────────────────────────────
 Changes  All       │ src/cache.rs                  Diff  Source │ Comments     2 open
                    │                                            │
 ▾ src              │    @@ -2,7 +2,8 @@ pub struct Cache;       │ c_01 src/cache.rs:5
▌    cache.rs   M 2 │  4  4      pub fn get(&self, key: u32) {   │ Why the fallback?
     client.rs    ? │  5    -        fetch(key)                  │
     old.rs       D │▌    5 +        self.lookup(key)          ● │ c_02 src/cache.rs:5–6
                    │     6 +            .unwrap_or_else(..)   │ │ Explain this chain.
                    │  6  7      }                               │
──────────────────────────────────────────────────────────────────────────────────────
 tab Focus  c Comment  v Select  s Diff/Source  e Editor  / Search  ? Help   All saved
```

Margin is not an editor, a Git client or an AI assistant. The editor edits, the
agent implements, Margin is the review layer between them.

## Workflow

1. An agent changes code in a repository.
2. Run `margin` in that worktree and read the changes.
3. Press `c` on a line (or `v` to select a range first) and write a comment.
   Comments are saved the moment you submit them.
4. Tell the agent to read the feedback. It runs `margin comments`.
5. The agent addresses the feedback and runs `margin resolve <id>`.
6. Reopen Margin to review the result. Comments follow their code when it
   moves and are flagged as outdated when it is gone; they are never dropped.

No agent integration is required beyond the CLI. See
[docs/agents.md](docs/agents.md) for instructions you can give an agent.

## Install

Margin needs Git on `PATH`. It runs on macOS and Linux.

```sh
cargo install --path .        # from a checkout; needs Rust 1.89 or newer
nix run .                     # with Nix flakes
```

Tagged releases publish prebuilt binaries for macOS and Linux (x86_64 and
arm64) on the GitHub releases page.

## Usage

```sh
margin                  # working tree relative to HEAD (staged, unstaged, untracked)
margin main...HEAD      # merge base of main and HEAD, relative to HEAD
margin HEAD~1..HEAD     # one revision relative to another
margin --source         # start in All Files / Source mode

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
| Anywhere | `tab` / `shift+tab` | Focus next / previous panel |
| | `1` `2` `3` | Focus Files / Viewer / Comments |
| | `[` `]` | Toggle Files / Comments panel |
| | `e` / `E` | Open the current file / the project in your editor |
| | `r` `?` `q` | Refresh, help, quit |
| Files | `j` `k` | Move (previews the file) |
| | `enter` | Open and focus the viewer; toggle a directory |
| | `h` `l` | Collapse / expand |
| | `f` | Toggle Changes / All Files |
| | `/` | Fuzzy file search |
| | `c` | Comment on the selected file |
| Viewer | `j` `k` `ctrl+d` `ctrl+u` `g` `G` | Move the cursor |
| | `h` `l` | Scroll horizontally |
| | `n` `N` | Next / previous hunk (or search match) |
| | `v` | Start or cancel a range selection |
| | `c` / `C` | Comment on the line or range / on the file |
| | `s` | Toggle Diff / Source |
| | `o` | Expand folded context |
| | `w` | Toggle line wrapping |
| | `/` | Search code |
| Comments | `j` `k` | Select a comment and show its source |
| | `enter` | Jump to it and focus the viewer |
| | `c` `d` `x` | Edit, delete (asks first), resolve or reopen |
| | `a` | Show or hide resolved comments |
| | `/` | Search comments |
| Editor | `ctrl+s` | Submit (`enter` inserts a newline, `esc` discards) |

The mouse works too: click to focus and select, drag to select a range, drag a
separator to resize a panel, scroll any panel.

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
next_hunk = ["]"]
```

Without an `[editor]` section Margin uses `$VISUAL` or `$EDITOR`. Every option,
keybinding and theme token is listed in
[docs/configuration.md](docs/configuration.md).

### Themes

`terminal` (the default) uses only your terminal's own colours and background.
Ten palettes are built in, five light and five dark, each derived from eight
seed colours:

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
scripts/pty-smoke.py        # drives the real binary in a pseudo-terminal
```

Known deviations from the 0.1 specification and remaining limitations are
recorded in [docs/deviations.md](docs/deviations.md).

## License

MIT
