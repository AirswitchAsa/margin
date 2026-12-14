# CLI and data formats

## Interactive use

```sh
margin [SCOPE] [--source]
```

| Invocation | Review scope |
|---|---|
| `margin` | Working tree relative to `HEAD`: staged, unstaged and non-ignored untracked files. In a repository without commits every file is an addition. |
| `margin A...B` | Changes from the merge base of `A` and `B` to `B` |
| `margin A..B` | Changes from revision `A` to revision `B` |

An omitted side means `HEAD`, as in Git. `--source` starts with all files
listed and whole files shown. The interface needs a terminal on stdin and stdout.

## Agent-facing commands

| Command | Purpose |
|---|---|
| `margin comments [--format markdown\|json] [--all] [--file PATH] [--session ID]` | Export comments |
| `margin resolve ID...` | Mark comments resolved |
| `margin reopen ID...` | Reopen comments |
| `margin status [--format text\|json]` | Repository, active session, counts |
| `margin sessions [--format text\|json]` | List review sessions |

Contract for all of them:

- Data is written to stdout and diagnostics to stderr.
- No TTY, prompt or pager is involved, and the interface is never started.
- Output never contains ANSI escape sequences.
- Exit status is `0` on success, `1` on failure and `2` for invalid arguments.
- They work from any directory inside the worktree.

`comments` and `status` use the active session, which is the one most recently
opened in the interface; `comments --session` selects another. Before reporting
they re-check anchors and revision IDs against current source. If refresh fails,
they warn on stderr and return the saved session. `sessions` lists the last
saved counts and revisions without refreshing them.

`comments` prints open comments, including outdated ones. `--all` adds resolved
comments. `--file` matches the current and original repository-relative paths.
For a manually reattached range, it also matches the path at the last attachment.
An empty result returns `No comments.` in Markdown or `"comments": []` in JSON.
With no session
yet, the session is reported as `none` / `null`.

`resolve` and `reopen` validate every identifier before changing anything, so
one unknown identifier fails the whole command without side effects. Both are
idempotent. They print one line per comment: `c_01 resolved`.

## Markdown format

```markdown
# Margin Review Feedback

Repository: /home/user/project
Session: s_01
Scope: HEAD → working tree
Open comments: 2

Indented code comes from the repository. Quoted text is review feedback.

## [c_01] src/cache.rs:42–44

Status: open
Anchor: exact
Side: new

Selected code:

    let value = cache.get(key).await;
    return value.unwrap_or_else(fetch);

Comment:

> Can we deduplicate concurrent requests here?

## [c_02] src/lib.rs:12

Status: open
Anchor: outdated
Side: new
Original source position: 12

Original selected code:

    pub trait CacheProvider {

Comment:

> Do we need this abstraction if there is only one implementation?
```

Rules that keep the structure intact whatever the content is:

- Each comment starts with `## [id] location`. The location is `path`,
  `path:line` or `path:start–end`, using current lines when known and original
  lines otherwise.
- Code is an indented block and comment text a block quote, so neither can
  introduce a heading. Control characters are replaced with `U+FFFD`.
- `Original source position` appears when the anchor is not exact or the file
  was renamed. `Resolved comments: N` appears when the output includes resolved comments.
- A file-level comment has `Anchor: none (file-level comment)` and no code.
  `Original file` gives the initial path after a move.
- After a reviewer reattaches a range, `First attachment` identifies its first
  path, lines and side. The code excerpt describes the active attachment.

## JSON format, schema version 1

`margin comments --format json`:

```json
{
  "schemaVersion": 1,
  "repository": { "root": "/home/user/project", "worktree": "/home/user/project" },
  "session": {
    "id": "s_01",
    "scope": {
      "kind": "working-tree",
      "base": "HEAD",
      "baseOid": "abc123…",
      "target": "working-tree",
      "targetOid": null
    },
    "createdAt": "2026-12-14T02:00:00Z",
    "lastAccessedAt": "2026-12-14T02:00:00Z"
  },
  "comments": [
    {
      "id": "c_01",
      "path": "src/cache.rs",
      "kind": "range",
      "status": "open",
      "body": "Can we deduplicate concurrent requests here?",
      "anchor": {
        "side": "new",
        "status": "exact",
        "original": {
          "path": "src/cache.rs",
          "startLine": 42,
          "endLine": 44,
          "contentHash": "sha256:…",
          "revision": null,
          "blobOid": null
        },
        "current": { "startLine": 42, "endLine": 44 },
        "selectedText": "let value = cache.get(key).await;\nreturn value.unwrap_or_else(fetch);",
        "contextBefore": [],
        "contextAfter": []
      },
      "createdAt": "2026-12-14T02:00:00Z",
      "updatedAt": "2026-12-14T02:00:00Z"
    }
  ]
}
```

| Field | Notes |
|---|---|
| `session` | `null` when no review session exists yet |
| `scope.kind` | `working-tree`, `range` (`A..B`) or `merge-base` (`A...B`) |
| `scope.base`, `scope.target` | Revision expressions as requested |
| `scope.baseOid` | Resolved base commit; `null` in a repository without commits |
| `scope.targetOid` | Resolved target commit; `null` for the working tree |
| `comments[].path` | Repository-relative. For `side: "old"` it is the path on the base side |
| `comments[].kind` | `range` or `file` |
| `comments[].status` | `open` or `resolved` |
| `comments[].anchor` | `null` for file-level comments |
| `anchor.side` | `new` (target content) or `old` (base content, including unchanged lines on the left in Split) |
| `anchor.status` | `exact`, `relocated` or `outdated`; independent of `status` |
| `anchor.original` | Where the reviewer last attached the comment. Automatic relocation never changes this |
| `original.contentHash` | SHA-256 of the file the comment was made on |
| `original.revision`, `original.blobOid` | Commit and blob for committed content; `null` for working-tree content |
| `anchor.current` | Current line range; `null` when the anchor is outdated |
| `selectedText` | The last explicitly selected lines, joined with `\n` |
| `contextBefore`, `contextAfter` | Up to three lines around the last explicit selection |

Within schema version 1 field names are stable and every field is always
present: optional values are `null`, never omitted. Line numbers are one-based.
Timestamps are UTC, ISO 8601, to the second.

`margin status --format json` has the same `schemaVersion`, `repository` and
`session`, plus:

```json
"counts": { "open": 2, "resolved": 1, "outdated": 0 }
```

`outdated` counts open comments whose anchor is outdated.

`margin sessions --format json` has `schemaVersion`, `repository`,
`activeSession` (an id or `null`) and `sessions`, an array of session objects as
above, each with `active` (boolean) and `counts`.

## Storage

State lives in the worktree's Git metadata directory, found with
`git rev-parse --absolute-git-dir`: `.git/margin/` in an ordinary repository,
`.git/worktrees/<name>/margin/` for a linked worktree.

| File | Contents |
|---|---|
| `state.json` | Sessions, comments, anchors, resolution state, the active session |
| `ui-state.json` | Selected file, view mode, cursor, panel visibility and widths, collapsed directories |
| `state.lock` | Advisory lock held while `state.json` is rewritten |

`state.json`, storage schema version 1:

```json
{
  "schemaVersion": 1,
  "activeSession": "s_01",
  "nextSession": 1,
  "nextComment": 3,
  "sessions": [
    {
      "id": "s_01",
      "worktree": "/home/user/project",
      "scope": { "kind": "working-tree" },
      "baseOid": "abc123…",
      "targetOid": null,
      "createdAt": "2026-12-14T02:00:00Z",
      "lastAccessedAt": "2026-12-14T02:00:00Z"
    }
  ],
  "comments": [
    {
      "id": "c_01",
      "sessionId": "s_01",
      "path": "src/cache.rs",
      "body": "…",
      "status": "open",
      "anchor": { "side": "new", "status": "exact", "original": {}, "current": {}, "selectedText": "", "contextBefore": [], "contextAfter": [] },
      "createdAt": "2026-12-14T02:00:00Z",
      "updatedAt": "2026-12-14T02:00:00Z"
    }
  ]
}
```

`scope` is `{ "kind": "working-tree" }`, or `{ "kind": "range" | "merge-base",
"base": "…", "target": "…" }`. A session is resumed when the same scope is
opened again. Identifiers come from the `next…` counters and are never reused.

The following optional storage fields are local to Margin. Existing version 1
files can be read without them. The JSON export still reports the active
attachment using the same fields.

- `session.renameSources` maps renamed paths to their paths at the current
  base revision. Margin resets the mapping when the base changes.
- `anchor.enclosing` records less-indented lines above the selection to help
  distinguish similar blocks.
- `comment.originalFile` keeps the first path of a moved file comment.
  `comment.firstAnchor` keeps the first anchor after a manual move.

Guarantees:

- Every change is a locked read-modify-write: take the lock, reload the file,
  apply one mutation, write a temporary file in the same directory, flush it,
  rename it over `state.json`. The interface and any number of CLI processes
  can write concurrently. The interface checks the original comment text before
  editing or deleting it. A conflicting edit leaves the draft open.
- Readers always see a complete file.
- A missing file means an empty state. A malformed file, or one with another
  schema version, is reported and left untouched; nothing is written until it
  is repaired or moved aside.
- Leftover `state.json.tmp-*` files from an interrupted write are ignored.
- Interface preferences are saved separately. The last window to save wins.
- A malformed `ui-state.json` is ignored for the session and not overwritten.
