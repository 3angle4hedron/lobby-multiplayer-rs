# Architecture

`lobby-multiplayer-rs` is one Rust binary (`lobby`) and one workspace. The binary can host a
lobby (`up`), act as a member CLI (`join`, `task`, `plan`, `status`, …), or be a worker
(`work`). There is no Python runtime, database server, or message broker: SQLite is the shared
board, the host's checkout is the integration target, and HTTP + SSE is the wire.

## Workspace

| crate | responsibility |
|---|---|
| `crates/lobby-core` | Pure task rules (`norm_touch`, `touches_overlap`, `touches_cover`, `task_conflicts`, `is_junk`), git state parsing + local-first sync/push decisions (`gitstate`), SQLite schema/store, atomic claims + leases + `claim_seq` fencing, snapshots, subprocess-with-timeout |
| `crates/lobby-gate` | Git integration: throwaway worktrees, `gate_check`, `integrate` (branch and patch paths), conflict naming, origin-moved push retry/reset, `status_of`/`status_json`, touches enforcement, `--no-ff` merge and push, `verify_main`, agent worktrees |
| `crates/lobby-brain` | Planner (`run_planner`, `apply_plan`), master brain (`run_brain`, `apply_brain`), auto mode state machine, JSON extraction, integrator and brain threads |
| `crates/lobby-http` | HTTP + SSE server: canvas page, board/join/claim/submit API, invites, brief (text/link/image), ideas, brain/auto endpoints, `/lobby`, `/repo.bundle` |
| `crates/lobby-cli` | The `lobby` binary: `up`, client commands, worker loop (`work`), `git status|sync` |

Dependency direction is acyclic: `lobby-core` has no workspace deps; `lobby-gate` and
`lobby-brain` build on `lobby-core` (and `lobby-gate`); `lobby-http` builds on core/gate/brain;
`lobby-cli` wires everything into one binary.

## Host process model

`lobby up` runs the HTTP server on the main thread and two background threads:

- **integrator** (`lobby-integrator`): polls for `state='submitted'`, fetches the branch or
  applies the patch in a throwaway worktree, enforces `touches`, runs the gate, merges
  `--no-ff` into `main`, pushes `origin HEAD:main`, then marks the task `merged` or rejects it.
- **brain** (`lobby-brain`, only with `--brain`, `--auto`, or `--brain-cmd`): wakes on
  `idea.created` / `task.merged` or every `--brain-interval` seconds and runs one pass.

Shared state lives in `Arc<App>`:

- one SQLite connection behind a `Mutex` (WAL; schema identical to the Python original),
- a snapshot/events channel with bounded (500) SSE subscribers,
- `plan_lock` (non-blocking; held across planner + apply) and `brain_lock`,
- meta keys in the `meta` table (`host_token`, auto state, `brain_merged_ids`, `brain_last_raw`).

The host token is a 32-hex secret generated once per state DB, stored in `meta.host_token`,
and written to `<state>/host.token` mode 0600. The state dir is 0700 and `lobby.db` is 0600.

## Request flow

1. **Join** (`POST /api/join` or an invite at `/i/<code>` → `POST /api/invite/redeem`) returns a
   member token and the lobby's name/goal/verify.
2. **Add work** (`POST /api/task`) validates the title, normalises `touches`, rejects absolute or
   `..` paths, validates `deps` (must exist, not self, not blocked, no cycle). The planner uses
   the same validator.
3. **Claim** (`GET /api/claim?bot=...`) reaps expired leases, skips tasks with unmerged deps or
   overlapping touches against `claimed`/`submitted` tasks, atomically flips one open task to
   `claimed`, bumps `claim_seq`, and returns the task including the fence token.
4. **Work** (`lobby work`) registers the bot, clones/fetches the repo (or `/repo.bundle` when
   git origin is unreachable), creates a private git worktree, runs the executor
   (`hermes chat -q ...` or `--exec`), heartbeats the claim, checks local acceptance, filters
   junk, commits, enforces `touches`, pushes the branch or submits a `format-patch` diff.
5. **Gate** re-fetches, re-checks `touches`, runs the task `accept` (or lobby `--verify`) and
   then `--verify` if different, merges and pushes. Any failure increments `attempts`; three
   (or `--max-attempts`) strikes block the task until a member runs `requeue`.

## Roles and gate modes

- `--host-writes-only`: `/api/brief`, `/api/invite`, `/api/plan`, `/api/brain`,
  `/api/auto/resume` require the host token; implies `--gate-verify-only`.
- `--gate-verify-only`: the gate runs only the host's `--verify`; member-authored `accept`
  commands never execute on the host.
- Both flags refuse to start without `--verify`. `--auto` also requires `--verify` because a
  `done` verdict is only accepted when `--verify` passes on `main`.

## Brain and auto mode

- `lobby plan` asks the host agent (`--planner-bin`, default `hermes`; `--planner-cmd` test
  hook) in a throwaway worktree and applies its JSON through the same task validator.
- `lobby brain` runs one pass: judges pending ideas, adds tasks, wires freshly merged work.
- `--auto`: when the board is idle (no open/claimed/submitted/blocked tasks, no waiting idea,
  nothing newly merged) the brain is asked for the next tasks or `{"done": true, "summary": ...}`.
  `done` requires an auto pass, at least one merged task, and `--verify` green on `main`. Two
  empty proposals mark the lobby `stalled`; exhausting the pass budget marks it `paused`;
  `lobby auto-resume` clears the state and buys `--auto-resume-rounds` extra passes while
  keeping `rounds_used` cumulative and hiding pre-resume chat via `auto_chat_floor`.

## Storage schema (shared with the Python original)

Tables: `lobby` (single row: name, goal, repo, repo_url, verify, lease_secs, created),
`members`, `bots`, `tasks` (title, spec, accept, touches JSON, deps JSON, priority, state,
claimant, lease_until, branch, attempts, claim_seq, last_error, note, patch, created, updated),
`events`, `notes`, `invites`, `brief`, `ideas`, `meta`. Older DBs missing `patch` or `claim_seq`
are migrated at startup. The host local path (`lobby.repo`) is stripped from `/api/state`.

## Wire surface

See [docs/API.md](docs/API.md) for the route and CLI reference. `GET /api/state` is the whole
board snapshot; `GET /api/events` is an HTTP/1.1 chunked SSE stream with an initial
`: lobby <name>` comment, `data: <json>` events, and `: ping` every 15 seconds. The SSE handler
writes and flushes each chunk itself so proxies and browsers see events immediately.

## Deliberate differences from the Python original

- `GET /lobby` serves the current `lobby` binary (self-contained join: fetch the binary, run it)
  instead of `GET /lobby.py` serving the Python script. The page and `lobby join` print the
  matching command.
- The worker stores a copy of the running binary in its checkout root and points room-chat
  helper commands at it instead of `python3 lobby.py`.
- The desktop plugin (`plugin/` in the Python repo) is intentionally not bundled; the Rust HTTP
  server serves the same page, including invite links, brief images, ideas and auto status.

Parity evidence and fixed gaps are recorded in [docs/PARITY.md](docs/PARITY.md).
