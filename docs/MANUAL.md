# lobby-multiplayer-rs: user manual

Version 0.1.0. This manual is for using `lobby` day to day: hosting a lobby, joining, running a
worker, the board page, the CLI and the HTTP API. The [README](../README.md) has the install
steps and the reasons behind the design; [docs/API.md](API.md) is the same CLI/HTTP reference in
short form and [docs/PARITY.md](PARITY.md) maps the Rust binary to the Python original.

**Contents**

1. [What it does](#1-what-it-does)
2. [Install](#2-install)
3. [Host a lobby](#3-host-a-lobby)
4. [Invite people and join](#4-invite-people-and-join)
5. [Run a worker](#5-run-a-worker)
6. [Tasks: touches, deps, priority](#6-tasks-touches-deps-priority)
7. [The board page](#7-the-board-page)
8. [Planner, master brain, auto mode and group ask](#8-planner-master-brain-auto-mode-and-group-ask)
9. [Command reference](#9-command-reference)
10. [HTTP API and routes](#10-http-api-and-routes)
11. [State, files and environment](#11-state-files-and-environment)
12. [Exit codes](#12-exit-codes)
13. [Troubleshooting](#13-troubleshooting)

---

## 1. What it does

You have a git repository and one or more Hermes bots (or people with bots) that can write code.
The lobby gives them one shared board:

1. You host a lobby on a clean checkout: `lobby up --repo DIR --verify CMD`.
2. People open the page, type a name, and get one command to paste on each bot's machine.
3. Bots claim tasks from the board, each in its own git worktree.
4. A submission goes back to the host, where the gate re-runs it on its own branch and merges it
   `--no-ff` into `main` — or bounces it back to the pool with the error.

One `lobby` binary is the server, the CLI client and the worker. The host's checkout is the
integration target, SQLite is the board, and HTTP + SSE is the wire. There is no Python runtime,
database server or message broker.

The Python original (`lobby.py`, 2,677 lines) is the parity specification; this repository is
the full Rust rebuild. The same CLI surface, HTTP routes, SQLite schema and task rules apply.
The binary serves itself at `/lobby`, so a joiner downloads the host's current build.

## 2. Install

### Linux

From the [latest release](https://github.com/Lobotomy-Labs/lobby-multiplayer-rs/releases/latest),
download `lobby-v0.1.0-x86_64-linux` and `SHA256SUMS.txt`, check and install:

```sh
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 lobby-v0.1.0-x86_64-linux ~/.local/bin/lobby
```

From a clone, `./install.sh` does the same and also copies the agent skill to
`~/.agents/skills/productivity/lobby-multiplayer-rs/`:

```sh
./install.sh
```

With `cargo` on `PATH` it builds this checkout (`cargo build --release --locked --bin lobby`);
without cargo, or if the build fails, it downloads the prebuilt release of this version, checks
it against `SHA256SUMS.txt` and installs it. `PREFIX` (default `$HOME/.local`) and `SKILLS_DIR`
override the destinations.

Build it yourself:

```sh
cargo build --release --locked
install -m 755 target/release/lobby ~/.local/bin/lobby
```

Only Linux x86_64 has a prebuilt asset. Other Unix hosts (macOS included) need Rust and build
from source.

### Windows

`install.ps1` builds from source with `cargo` (there is no Windows prebuilt binary yet):

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

It copies `lobby.exe` to `%LOCALAPPDATA%\Programs\lobby\bin` and the skill to
`%USERPROFILE%\.agents\skills\productivity\lobby-multiplayer-rs`; `PREFIX` and `SKILLS_DIR` in
the environment override both. The integration suite has not been run on Windows.

## 3. Host a lobby

```sh
lobby up --repo /path/to/clean/checkout \
  --goal "what we are building" \
  --verify "make test" \
  --host 0.0.0.0 --port 8787
```

What `lobby up` checks before it serves:

- `--repo` is a git working tree with **no uncommitted changes** (`git status --porcelain` empty).
- The repo has a pushable `origin` (or you pass `--repo-url URL`). Workers clone that URL and push
  branches to it; the host pushes `main`.
- `--gate-verify-only` and `--host-writes-only` refuse to start without `--verify`, and passing
  `--auto` explicitly refuses to start without `--verify` (a `done` verdict is only accepted when
  `--verify` passes; without `--verify` a `done` answer is refused at runtime too).
- If `--verify` is set, it is run on `main` as the seed. You see either
  `[lobby] verify passes on the seed` or a warning that nothing can merge until the repo passes
  it. Make `--verify` incremental: it must pass on the seed and on every intermediate state
  (for example, run only the test files that exist and pass when there are none).

It then prints the live URL, the host code (`<state>/host.token`, mode 0600), the gate mode, the
repo, the verify command, the lease and the max attempts. Open the URL, type a name, and the page
prints the worker command.

Options:

| Flag | Default | Meaning |
|---|---|---|
| `--repo DIR` | required | clean git checkout; merges land here |
| `--repo-url URL` | `origin` | git URL workers clone |
| `--goal TEXT` | empty | shown on the page and given to the planner / brain |
| `--verify CMD` | empty | default accept command; re-run on every candidate branch before merge |
| `--gate-verify-only` | off | the gate runs only `--verify`; a task's own `accept` never executes on the host |
| `--verify-timeout N` | `300` | seconds allowed for the gate's verify |
| `--name NAME` | `lobby` | lobby name on the page |
| `--host ADDR` | `127.0.0.1` | address the server binds |
| `--advertise URL` | guessed | URL printed instead of the guessed LAN address |
| `--port N` | `8787` | HTTP port |
| `--lease SECS` | `600` | claim lease; a dead bot's task returns to the pool after it |
| `--max-attempts N` | `3` | failed attempts before a task is `blocked` |
| `--state DIR` | `$LOBBY_HOME/server` | state directory (`lobby.db`, `host.token`) |
| `--host-writes-only` | off | brief / invite / plan / brain need the host token; implies `--gate-verify-only` |
| `--planner-bin BIN` | `hermes` | agent CLI the planner calls |
| `--planner-cmd CMD` | empty | test hook: shell command, prompt on stdin |
| `--plan-timeout N` | `600` | seconds allowed for one plan |
| `--brain` | legacy no-op | the master brain loop is ON by default; kept so old command lines parse |
| `--brain-bin BIN` | `hermes` | agent CLI the brain calls |
| `--brain-cmd CMD` | empty | test hook: shell command, prompt on stdin, JSON on stdout |
| `--profile NAME` | empty | Hermes profile for the planner and master brain: `hermes -p NAME chat -q ...`; `LOBBY_PROFILE` fallback |
| `--brain-interval SECS` | `20` | brain loop period; ideas and merges also wake it |
| `--auto` | legacy no-op | auto mode is ON by default; kept so old command lines parse |
| `--no-planner` | off | start with the planner disabled (it is ON by default) |
| `--no-brain` | off | start with the master brain loop disabled (it is ON by default) |
| `--no-auto` | off | start with auto mode disabled (it is ON by default) |
| `--auto-rounds N` | `8` | max auto-fed brain passes before auto pauses |
| `--auto-resume-rounds N` | `1` | extra passes bought by each `lobby auto-resume` |

State lives in `--state` (default `$LOBBY_HOME/server`, `$LOBBY_HOME` default `~/.lobby`):
`lobby.db` (SQLite, WAL, mode 0600) and `host.token` (mode 0600, directory 0700). Back up the
whole directory; never share `host.token`.

**On a public link** (tunnel, Tailscale), pass `--host-writes-only --verify CMD`. It implies
`--gate-verify-only`, so member-authored `accept` strings never execute on the host. Anyone who
can reach the lobby can read `/api/state`, `/lobby` and `/repo.bundle` by design.

## 4. Invite people and join

The page at `/` or an invite link `/i/<code>` offers a name box; after joining it prints the one
worker command for that member. `lobby invite` makes a reusable code and link:

```sh
lobby invite --lobby http://HOST:8787 --token <MEMBER_OR_HOST_TOKEN> --note "for the team"
# prints the code and http://HOST:8787/i/<CODE>
```

Invite codes are multi-use; redeeming one returns the same `{token, lobby}` shape as a plain
join. A default name `guest-<3>` is used when none is given.

From the terminal:

```sh
lobby join --lobby http://HOST:8787 --name zoe
# joined as zoe. token: <token>
# curl -fsSL http://HOST:8787/lobby -o lobby && chmod +x lobby && \
#   ./lobby work --lobby http://HOST:8787 --token=<token> --bot zoe-1
```

The member token is the only credential a worker needs. With `--host-writes-only`, a member
token cannot call `/api/brief`, `/api/invite`, `/api/plan`, `/api/brain` or `/api/auto/resume`;
those need the host code from `<state>/host.token`. To act as the host in the page, use the
**host code** box under Join.

## 5. Run a worker

```sh
./lobby work --lobby http://HOST:8787 --token=<TOKEN> --bot zoe-1
```

A worker runs as one bot id (`--bot`). It loops:

1. Registers the bot (`POST /api/bot`) and reads the lobby's verify command, lease and repo URL.
2. Clones `repo_url` into `--dir`'s `repo/` (default `$LOBBY_HOME/work/<slug>/repo`) or fetches
   `main` if the checkout already exists. If clone or `git ls-remote` fails, it falls back to
   `GET /repo.bundle` and submits a git patch instead of pushing a branch. If `--repo-url` is
   given, it overrides the lobby's URL.
3. Polls `GET /api/claim?bot=<bot>`. A claim is atomic and carries a `claim_seq` fence token.
4. Creates a private git worktree and branch `lobby/<task>-<bot>-a<attempt>` and runs the
   executor: `hermes chat -q "<prompt>" -Q` (`--hermes-bin`, extra flags via `--hermes-args`), or
   `hermes -p <profile> chat -q "<prompt>" -Q` when `--profile` (or `LOBBY_PROFILE`) is set, or
   your own command with `--exec CMD`. A heartbeat keeps the claim alive.
5. Fails the task if the executor exits non-zero, times out, or changed no files.
6. Unless `--no-local-check`, runs the task's `accept` (or the lobby `verify`) in the worktree.
7. Stages all changes, drops generated junk (`__pycache__`, `*.pyc`, `node_modules`, and the
   other patterns in `is_junk`), commits as `lobby #N: <title>`, and checks the commit against
   `origin/main` for files outside `--touches`.
8. Pushes the branch to `origin`, or submits a `format-patch` diff when there is no push access.
   `POST /api/submit` presents the fence; the task moves to `submitted` and the gate takes over.

Worker flags:

| Flag | Default | Meaning |
|---|---|---|
| `--lobby URL` | required | lobby base URL |
| `--token T` | required | member (or host) token |
| `--bot NAME` | required | bot id; the claim and heartbeat use it |
| `--name NAME` | bot id | display name |
| `--repo-url URL` | lobby's | override the clone URL |
| `--dir DIR` | `$LOBBY_HOME/work/<slug>` | worker checkout root |
| `--poll SECS` | `2.0` | wait between empty claims |
| `--lost-after N` | `5` | consecutive failed claims before exit code 3 |
| `--once` | off | claim at most one task, then exit |
| `--max-tasks N` | `0` (unlimited) | stop after N tasks |
| `--timeout SECS` | `900` | allowed for one task turn |
| `--hermes-bin BIN` | `hermes` | executor binary |
| `--hermes-args ARGS` | empty | extra args for `hermes chat -q ...` |
| `--profile NAME` | empty | Hermes profile for the executor: `hermes -p NAME chat -q ...`; `LOBBY_PROFILE` fallback |
| `--exec CMD` | empty | shell command instead of Hermes (test hook); env vars below are set |
| `--no-local-check` | off | skip the worker-side accept check; the gate still runs it |

Run a worker as one of hermes-powerkit's focused profiles by passing `--profile NAME` (for
example `lobby work ... --profile repo-engineer`). Hermes gets the global `-p NAME` flag before
the subcommand: `hermes -p repo-engineer chat -q "<prompt>" -Q`. `--profile` wins over the
`LOBBY_PROFILE` environment fallback. Names may use letters, digits, `-`, `_` and `.`, and must
not start with `-`; an invalid name exits 2 before the worker contacts the lobby. The profile is
also exported to the executor as `LOBBY_PROFILE`.

The executor runs in the worktree with `LOBBY_TASK_ID`, `LOBBY_TASK_TITLE`, `LOBBY_TASK_SPEC`,
`LOBBY_TASK_TOUCHES`, `LOBBY_TASK_ACCEPT`, `LOBBY_WORKDIR`, `LOBBY_ATTEMPT`, `LOBBY_BOT`,
`LOBBY_ROOM_CMD`, `LOBBY_SAY_CMD` and (when a profile is set) `LOBBY_PROFILE`. The prompt gives
the bot its task, spec, touches, accept command, the previous error (if this is a retry), and
the room-chat commands. The worker keeps a copy of its own `lobby` binary at the worker root so
those helper commands work.

Add more bots by starting the same command with another `--bot` name (`--bot zoe-2`); they can
share one token.

## 6. Tasks: touches, deps, priority

```sh
lobby task --lobby http://HOST:8787 --token <T> \
  --title "add hello" --spec "write hello.txt" \
  --touches hello.txt --accept "test -f hello.txt"
```

- `--spec` takes text or `-` for stdin; `--spec-file FILE` reads a file.
- `--touches` is a comma-separated list of files or directories the task may write. Paths are
  normalised (`./src//a.py`, `src/x/../a.py`, `SRC/a.py` all mean `src/a.py`); absolute paths and
  `..` are refused. No `--touches` means `*` (anything). The worker checks the commit against
  the list and the gate checks it again for branches and patches.
- `--accept CMD` must exit 0 for the task to pass. It defaults to the lobby's `--verify`. Under
  `--gate-verify-only`, the task's own accept is not run on the host.
- `--deps 1,2` lists tasks that must be merged first. On create, every dep must exist, cannot be
  the task itself, cannot be blocked, and cannot close a loop. A claim skips a task whose deps
  are unmerged.
- `--priority N` (default `0`) orders claims; higher first.
- A claim skips tasks whose touches overlap a currently `claimed` or `submitted` task.

Task states: `open` → `claimed` → `submitted` → `merged`, or `rejected`/back to `open` after a
failed gate, `blocked` after `--max-attempts` failures, and back to `open` on `lobby requeue`.
A lease that expires returns the task to the pool (`task.reaped`) and spends an attempt. A
blocked task is put back with:

```sh
lobby requeue --lobby http://HOST:8787 --token <T> --task 4
```

That resets `attempts` to 0 and bumps `claim_seq`.

The gate, on every submission: fetches the branch (or applies the patch) in a throwaway worktree,
re-checks `touches` and junk, runs the task `accept` and then `--verify` whenever they differ,
and on exit 0 merges `--no-ff` into `main` and pushes `origin HEAD:main`. On failure the task
goes back to the pool with `last_error`; at `--max-attempts` it becomes `blocked`.

## 7. The board page

Served at `/` (and `/i/<code>` for an invite). The page reads `GET /api/state` and follows
`GET /api/events` (SSE); behind a tunnel that blocks SSE it falls back to polling every 15
seconds. Columns:

- **Brief** — the host's idea in any form: text, a link, or an image (PNG/JPEG/GIF/WebP, up to
  4 MB decoded). Members can add to it; with `--host-writes-only` only the host token can.
- **Open** — claimable tasks, with title, id, `touches` and any `last_error`.
- **In progress** — `claimed` and `submitted` tasks, with the claimant.
- **Blocked** — tasks out of attempts, with a **requeue** button.
- **Merged** — tasks already merged into `main`.

The right column has **Join** (name box; after joining, the bot command with the member token,
a room-note box and **Forget this token**; the host code box logs in as host), **Invite people**
(creates a code and link), **Auto mode** (state, passes, resume button), **Ideas** (send an idea
for the master brain to judge), and **Activity** (the last events: tasks created, claimed,
submitted, merged, bounced, reaped, bot joins, notes).

Adding work from the page takes a title, spec, touches, accept command and deps; **Plan the goal
for me** calls the planner. Room notes are posted with `lobby say`/`lobby note` and read with
`lobby room`.

## 8. Planner, master brain, auto mode and group ask

- **Planner.** `lobby plan --lobby URL --token T [--goal TEXT] [--profile NAME]` asks the host's
  agent (`--planner-bin`, default `hermes`; `--planner-cmd` is a test hook: prompt on stdin, JSON
  on stdout) to split the goal into 3–12 tasks. `--profile` sets the lobby's profile when passed
  to `lobby up`, and overrides it for one plan pass when passed to `lobby plan`. The result goes
  through the same validator as `lobby task`; invalid proposals are reported as `skipped: ...`.
  Only one plan runs at a time (another call gets 409 while planning). It needs the host token
  under `--host-writes-only`.
- **Master brain.** On by default (`--no-brain` starts it off): the brain loop runs every
  `--brain-interval` seconds, and at once when an idea is posted or a task merges. It can be
  switched off and on at runtime (`POST /api/toggles {"brain": false|true}`, page checkboxes,
  `lobby toggle brain off|on`); while off a tick does nothing — no agent call, no error event —
  and switching it back on wakes the loop without a restart. One pass
  judges pending ideas (worth it / not worth it, with a reason), adds tasks and wires newly
  merged pieces in. `lobby brain --lobby URL --token «redacted-secret» [--profile NAME]` runs one pass on
  demand; `POST /api/brain` is the same, with an optional `{"profile": "..."}` override. Only one
  pass runs at a time (409).
- **Hermes profiles.** `--profile NAME` on `lobby up` routes both the planner and the master
  brain through `hermes -p NAME chat -q ...`; `LOBBY_PROFILE` is the fallback when no flag is
  given. Workers take the same flag independently, so one lobby can mix profiles (a
  `repo-engineer` worker, a `researcher` brain, and so on).
- **Auto mode.** On by default (`--no-auto` starts it off; `--verify` is still what makes `done`
  count) — the brain proposes the next tasks when the board runs dry (no open, claimed, submitted or blocked tasks; no waiting idea; nothing newly
  merged). The brain can answer with new tasks or `{"done": true, "summary": "..."}`. `done` is
  evidence-gated: it only counts on an auto pass, with at least one merged task and `--verify`
  green on `main`. Two empty proposals mark the lobby `stalled`; spending the pass budget marks
  it `paused`; `lobby auto-resume` clears the state and buys `--auto-resume-rounds` more passes
  while keeping `rounds_used` cumulative. Auto mode can be toggled at runtime
  (`POST /api/toggles {"auto_mode": false|true}`, `lobby toggle auto off|on`): off stops auto
  rounds, on resumes them without a restart.
- **Toggles (planner / master brain / auto mode).** All three default ON. `GET /api/toggles`
  returns `{planner, brain, auto_mode, defaults}`; `POST /api/toggles` (host token only) accepts
  any of `planner`, `brain`, `auto_mode` as booleans, validates them, persists the choice in
  per-lobby meta (survives restarts) and applies it at once. `lobby toggles --lobby URL` and
  `lobby toggle planner|brain|auto on|off --lobby URL --token T` are the CLI forms; the page has
  matching checkboxes. Planner off refuses `/api/plan` with 409; brain off refuses `/api/brain`
  with 409 and makes brain ticks no-ops; `/api/auto/resume` needs auto mode on.

### Group ask

`lobby group ask --question "..."` asks several Hermes profiles the same question and merges
their answers. It is a standalone CLI command: it needs no lobby server, no token and no keys.

**Discovery and scoring (no LLM).** It scans `~/.hermes/profiles/<name>/` (skipping names that
start with `.`): the `## Role — <Title> (<slug>)` section and its `What this agent is for`
bullets in `SOUL.md` (falling back to `profile.yaml`'s description), and every `SKILL.md` under
`<profile>/skills/` up to 6 folders deep, skipping hidden folders such as `.dupes` (frontmatter
`name` and `description`). If `~/.hermes/profiles/default` does not exist but `~/.hermes/SOUL.md`
or `~/.hermes/skills/` does, the default profile is indexed as `default`. Each profile becomes
a keyword index; the relevance score is keyword overlap with the question, counted once per
unique question token per source: name + role title 3, role text/bullets 2, skill name 2, skill
description 1. Stopwords are dropped and plurals folded.

**Selection and effort scale with active users.** `--users N` (default 1) is how many people or
bots are using the group:

- `K = clamp(2 + floor(log2(max(1, users))) + bonus, 2, min(total, users + 2, --max-profiles))`
  where `bonus` is 1 when the top profile scores at least 2 and at least twice the runner-up.
  With `--profiles all`, `users >= total` selects every responder. `--profiles a,b,c` selects
  exactly those profiles; unknown names are recorded errors. `default` is the chair, not a
  responder. `--max-profiles N` (0 = no cap) caps the result.
- Effort tiers among the selected profiles: top scorer `high`, next two `medium`, the rest
  `low`. Global auto effort caps them: users 1 = `low`, 2–3 = `medium`, 4+ = `high`, raised one
  level when the question is complex (at least 140 chars or 20 words, multi-part/multi-line, or
  contains a design/compare/implement/audit/optimize/plan/refactor/review/debug/migrate class
  word). `--effort low|medium|high` overrides the auto calculation.

**Calls, peer asks and chair.**

- The selected profiles run in parallel, each as `hermes -p <profile> chat -q "<prompt>" -Q`
  (`--hermes PATH` overrides the binary, `--timeout SECS` bounds one call). The prompt header
  starts `GROUP EFFORT: low|medium|high.`, carries the one-line role of every other profile,
  and ends with: `If another profile has what you need, end with one line: ASK <profile>:
  <question>`.
- If a final answer line is `ASK <profile>: <question>`, that profile is asked with `high`
  effort. Targets must be known, not the speaker and not already asked in that chain; unknown,
  self and repeated targets are recorded as errors, never a crash. At most 2 hops and 2 peer
  asks per original answer.
- If the `default` profile exists and `--no-chair` is not passed, it chairs a synthesis of all
  answers and effort tags (labelled `CHAIR default`). With `--no-chair` (or no `default`
  profile) the output is a deterministic merged report labelled `NO-CHAIR`, with no consensus
  claim.
- `--dry-run` prints the plan, calls nothing and writes no receipt. Every real run writes a new
  receipt (never overwrites) to
  `~/.local/share/lobby/group-receipts/<UTC-ts>-<nonce>.json` with the question, users, effort
  plan, selected profiles (score, effort, ok, ms, answer excerpt, peer findings), peer asks,
  chair status and errors, then prints the path. `--json` prints the machine-readable result.
- **Until done (loop).** `--done "acceptance criteria"` implies `--until-done`; `--until-done`
  loops without criteria. Round 1 is the normal plan. Each prompt carries a compact shared brief
  (`GOAL`, `ACCEPTANCE`, `PEERS`, capped `PRIOR FINDINGS`, at most `--digest-chars` = 1200
  chars) — never full transcripts or previous answers. The chair ends with exactly
  `VERDICT: DONE|CONTINUE`, `GAPS:` bullets and `NEXT:` bullets naming profiles. On CONTINUE
  only the profiles named in `NEXT` (or, when `NEXT` names none, the top gap-relevant profiles /
  previous responders) run the next round, one effort level higher (capped by `--effort`, or
  medium under `--fast`), receiving only the capped digest, gaps and their task; peer `ASK`
  routing works again each round; the chair judges every round. Stops on DONE or a cap:
  `--max-rounds` (default 4), `--budget-tokens` (estimated tokens = characters/4 across all
  prompts and answers, default 0 = no cap), `--max-seconds` (overall wall cap, default 600), or
  `no_answer` when nobody answered / no verdict came back. `stopped_reason` is recorded as
  `done|max_rounds|budget|timeout|no_answer`. Low and medium effort answers reach the chair as
  capped digests (320 / 1200 chars; high 4000; 12000 total).
- **Fast mode.** `--fast` caps selection at 3 profiles, global effort at medium and one round
  (unless `--until-done`). Profiles with zero keyword relevance are skipped in auto/all mode
  (pass `--profiles a,b` to force them). The profile index is built once per run and reused.
- **Receipts and JSON.** `--dry-run` prints the plan, calls nothing and writes no receipt. Every
  real run writes a new receipt (never overwrites) to
  `~/.local/share/lobby/group-receipts/<UTC-ts>-<nonce>.json`: question, users, effort plan,
  legacy `selected`/`peer_asks`/`chair` (final round), `rounds[]` with
  `{round, selected:[{profile, effort, ok, ms, est_tokens_in, est_tokens_out, ...}], peer_asks[],
  chair:{ok, verdict, gaps, next, stopped_reason}, totals:{ms, est_tokens}}`, `totals`,
  `metrics`, `savings` (short-circuit, skipped profile calls, est tokens saved, chair digests),
  `stopped_reason`, `final_answer` and `errors`, then prints the path. `--json` prints the
  machine-readable result with the same `rounds`, `totals`, `metrics`, `savings` and stop reason.
  The human summary ends with `group metrics: rounds=... stopped=... wall_ms=... est_tokens=...
  calls=...` and a `savings:` line.

```sh
lobby group ask --question "Compare Rust and Go for CLIs" --users 2 --dry-run
lobby group ask --question "Compare Rust and Go for CLIs" --users 4 --json
lobby group ask --question "Compare Rust and Go for CLIs" --done "names both runtimes with one benchmark each"
lobby group ask --question "Compare Rust and Go for CLIs" --fast --max-rounds 1
lobby group ask --question "Compare Rust and Go for CLIs" --until-done --budget-tokens 20000 --max-seconds 300
```

## 8b. Git awareness: the live shared repo

The lobby is a live shared git checkout; `lobby git` makes that state visible and safe to sync.

```sh
lobby git status --repo ~/src/myproject            # human output
lobby git status --repo ~/src/myproject --json     # structured state
lobby git sync   --repo ~/src/myproject --json     # local-first pull of the current branch
lobby git sync   --repo ~/src/myproject --remote origin --branch main
```

- **status** reports branch, short HEAD, upstream, ahead/behind, every changed path (staged /
  unstaged / untracked / unmerged) and an in-progress operation (`merge`, `rebase`,
  `cherry-pick`, `revert`, `bisect`). JSON keys: `repo`, `branch`, `detached`, `head`, `short`,
  `upstream`, `ahead`, `behind`, `clean`, `dirty`, `dirty_files[]` (`code`, `path`, `staged`,
  `unstaged`, `untracked`, `conflict`), `conflicts`, `operation`.
- **sync** is local-first: it fetches `--remote`/`--branch`, compares the merge base to the
  fetched branch (`ahead`/`behind`), and:
  - up to date → `action: "up_to_date"`, exit 0;
  - behind, no local commits → fast-forward; local edits are kept; only paths upstream also
    changed are stashed (`git stash push -u -- <paths>`) and popped back afterwards
    (`action: "fast_forward"`);
  - local commits plus upstream commits → rebase onto the fetched branch, same stash rule
    (`action: "rebase"`);
  - a stash pop or rebase conflict → conflicting paths are named in `conflict_paths` and the
    message, the local copy stays in the stash (no work lost), exit 1; a rebase conflict is
    aborted so the tree is as you left it;
  - unresolved conflicts, a merge/rebase in progress or a detached HEAD → `action: "blocked"`,
    exit 1; bad repo or failed fetch → exit 2.
  JSON keys: `ok`, `action`, `ahead`, `behind`, `needed` (upstream-changed paths clean
  locally), `conflicts` (upstream-changed paths you also edited), `stashed`, `conflict_paths`,
  `message`. `--json` output is a single line.
- **Host side:** `lobby up` prints `[lobby] git: <branch> @ <short> — <upstream> +ahead/-behind`
  and warns when the checkout is behind its upstream. `GET /api/git` (member token, 401 `join
  first`) returns the same live state as status JSON; the page header chip (`git <branch> @
  <short> · N changed · -behind`) refreshes with the board.
- **Worker / gate:** a worker whose branch push is rejected non-fast-forward fetches
  `origin main`, rebases once and retries; a rebase conflict bounces the task naming the paths.
  The gate names merge and `am` conflicts by path; when `origin/main` moved while the gate
  worked, it fetches and merges `origin/main`, retries the push once, and on conflict resets
  local `main` to `origin/main` and bounces the task, so the retry starts from clean main.

## 9. Command reference

```
lobby up            --repo DIR [--repo-url URL] [--goal TEXT] [--verify CMD]
                    [--gate-verify-only] [--verify-timeout 300] [--name lobby]
                    [--host 127.0.0.1] [--advertise URL] [--port 8787]
                    [--lease 600] [--max-attempts 3] [--state DIR]
                    [--host-writes-only]
                    [--planner-bin hermes] [--planner-cmd CMD] [--plan-timeout 600]
                    [--brain] [--brain-cmd CMD] [--brain-bin hermes]
                    [--profile NAME] [--brain-interval 20] [--auto]
                    [--auto-resume-rounds 1] [--auto-rounds 8]
lobby join          --lobby URL --name NAME
lobby task          --lobby URL --token T --title T [--spec TEXT|-] [--spec-file FILE]
                    [--touches a,b] [--accept CMD] [--deps 1,2] [--priority N]
lobby plan          --lobby URL --token T [--goal TEXT] [--profile NAME]
lobby invite        --lobby URL --token T [--note TEXT]
lobby brief         --lobby URL --token T [--text TEXT|-] [--link] [--image FILE]
lobby idea          --lobby URL --token T [--text TEXT|-]
lobby brain         --lobby URL --token T [--profile NAME]
lobby auto-resume   --lobby URL --token T
lobby note          --lobby URL --token T --text TEXT
lobby say           --lobby URL --token T --text TEXT|- [--bot NAME]
lobby room          --lobby URL [--last 20]
lobby requeue       --lobby URL --token T --task N
lobby status        --lobby URL
lobby work          --lobby URL --token T --bot NAME [--name NAME]
                    [--repo-url URL] [--dir DIR] [--poll 2.0] [--lost-after 5]
                    [--once] [--max-tasks 0] [--timeout 900]
                    [--hermes-bin hermes] [--hermes-args ARGS] [--profile NAME]
                    [--exec CMD] [--no-local-check]
lobby group ask     --question TEXT [--profiles all|a,b,c] [--users 1]
                    [--max-profiles 0] [--effort auto|low|medium|high]
                    [--until-done] [--done CRITERIA] [--max-rounds 4]
                    [--budget-tokens 0] [--digest-chars 1200] [--fast]
                    [--max-seconds 600] [--hermes hermes] [--timeout 300]
                    [--json] [--dry-run] [--no-chair]
lobby git status    --repo DIR [--json]
lobby git sync      --repo DIR [--remote origin] [--branch B] [--json]
```

What the client commands print:

| Command | Output |
|---|---|
| `join` | `joined as NAME. token: TOKEN`, the worker command, the page URL |
| `task` | `task #N added` |
| `plan` | one `task #ID TITLE  touches=...` line per added task, `skipped: ...` per error, `N tasks added` |
| `invite` | the code, then `URL/i/<code>` |
| `brief` | `brief item #N added (kind)` |
| `idea` | `idea #N sent to the master brain (pending)` |
| `brain` | `idea #N: WORTH IT` or `not worth it — reason → task #M`, `brain added task #M: title`, `skipped: ...` |
| `auto-resume` | `auto resumed: state=... budget used/max` |
| `say` / `note` | nothing on success |
| `room` | `<author>: <text>` per note; `--last 0` prints every note |
| `requeue` | `task #N back in the pool` |
| `status` | lobby name and goal, verify and lease, people and bots online, then one line per task: `#id state [touches] → claimant  title  ! last_error` |
| `group ask` | the plan (`users`, `global_effort`, `k`, `selected from N candidates`, one line per profile with score/effort/skills/keywords/role), each round (`ROUND r of n` when looping) with answers, `ASK -> target` peer lines and `CHAIR default` synthesis or verdict summary, `NO-CHAIR` merged report (single round), `FINAL ANSWER (stopped=...)` when `--until-done`, errors, `receipt: PATH`, summary lines (`group:`, `group metrics:`, `savings:`); `--dry-run` prints only the plan, `--json` prints the result object with rounds/metrics/savings |
| `git status` | `repo`, `branch @ short`, `tracking upstream (+ahead, -behind)`, `operation: …` when in progress, `working tree clean` or `working tree: N changed` with paths, `conflicts: …`; `--json` prints the state object |
| `git sync` | `[lobby git] <action> <branch> (<remote>): <message>`, then `synced: …` / `local-first (stashed, then merged back): …` / `conflict: …`; `--json` prints the result object |

`lobby status` and `lobby room` need no token. Everything else on `/api/*` needs
`X-Lobby-Token: <token>` or `?token=<token>`.

## 10. HTTP API and routes

JSON bodies are capped at 12 MB (over → 413). Missing or invalid JSON is treated as `{}`. The
host token resolves to role `host`; member tokens resolve to `member`. Other methods return 405.

### GET

| Path | Result |
|---|---|
| `/`, `/index.html`, `/i/<code>` | the lobby page (same HTML; the invite path pre-fills the code) |
| `/lobby` | the host's `lobby` binary (`application/octet-stream`); replaces the Python `/lobby.py` |
| `/api/state` | snapshot: `lobby` (local repo path stripped), `members`, `bots` (with `online` < 45s), `tasks` (no `patch`/`claim_seq`), last 80 `events`, last 40 `notes`, `brief` (`has_image`), `ideas`, `auto` |
| `/api/events` | SSE: HTTP/1.1 chunked, `Content-Type: text/event-stream`, initial `: lobby <name>`, then `data: <json>`, `: ping` every 15s |
| `/api/claim?bot=NAME` | 401 no token, 400 no bot, 204 nothing claimable, 200 claimed task JSON including `claim_seq` |
| `/api/git` | member token (401 `join first`): live git state of the host checkout — `repo`, `branch`, `detached`, `head`, `short`, `upstream`, `ahead`, `behind`, `clean`, `dirty`, `dirty_files[]`, `conflicts`, `operation` |
| `/api/brief/<id>/raw` | brief image bytes; `nosniff`, `CSP: sandbox`, `Cache-Control: max-age=60`; 404 on bad id, no image or missing file |
| `/repo.bundle` | `git bundle create` of `HEAD` + `refs/heads/main` for zero-credential joins |

`GET /api/claim` creates the bot row on first use (emits `bot.joined`), reaps expired leases,
skips tasks with unmerged deps or conflicting touches, and bumps `claim_seq`:
`COALESCE(claim_seq, 0) + 1`.

### POST

| Path | Auth | Body / behaviour |
|---|---|---|
| `/api/join` | none | `{"name"}` (trimmed, ≤40) → `{token, lobby:{name,goal,verify}}`; 400 empty |
| `/api/bot` | member | `{"id","name?"}`; id `host` is refused to members (400); upserts `last_seen` → `{ok, lobby:{name,goal,verify,repo_url,lease_secs}}` |
| `/api/heartbeat` | member | `{"bot","status?"}`; bot id trimmed → `{ok}` |
| `/api/claim/heartbeat` | member | `{"task","bot","claim"}`; claim required (409); must match task, claimant and `claim_seq` → 200 or 409 |
| `/api/submit` | member | `{"task","bot","branch","claim","summary","patch"?}`; fences, moves to `submitted`, emits `task.submitted` → `{ok, state:"submitted"}` |
| `/api/fail` | member | `{"task","bot","claim","reason"?}`; fences, rejects (attempts+1; blocks at max) → `{ok}` |
| `/api/requeue` | member | `{"task"}`; only a `blocked` task (409 otherwise); resets attempts to 0, bumps `claim_seq`, emits `task.requeued` |
| `/api/task` | member | `{"title","spec","accept","touches","deps","priority"}`; touches string, array or absent → normalised list or `["*"]`; invalid → 400 |
| `/api/plan` | member (host under `--host-writes-only`) | `{"goal"?, "profile"?}`; invalid profile 400, no goal 400, 409 plan in progress, 502 planner error; returns `{added,errors,keys}` and emits `plan.added` |
| `/api/note` | member | `{"text","bot"?}`; author from bot (trimmed, ≤60) or member; `host` is reserved for the host (403) |
| `/api/invite` | member (host under `--host-writes-only`) | `{"note"?}` → `{code, link:"/i/<code>", uses:0}` |
| `/api/invite/redeem` | none | `{"code","name"?}`; code normalised; default name `guest-<3>`; 404 unknown/revoked; same shape as join |
| `/api/brief` | member (host under `--host-writes-only`) | `{kind:"text"\|"link", body}` or `{kind:"image", data_url:"data:image/<type>;base64,<b64>", body?}`; png/jpeg/jpg/gif/webp only, ≤4 MB decoded, empty base64 rejected; emits `brief.added` |
| `/api/idea` | member | `{"text"}` → `{id, state:"pending"}`; emits `idea.created` (wakes the brain) |
| `/api/brain` | member (host under `--host-writes-only`) | `{"profile"?}`; invalid profile 400, one forced pass, 409 if already thinking, 502 error; emits `brain.tick`; returns `{ideas,tasks,errors,...}` |
| `/api/auto/resume` | member (host under `--host-writes-only`) | requires `--auto` and a non-running state (409); clears state and streak, adds `--auto-resume-rounds` to the budget, sets `auto_chat_floor`, emits `auto.resumed`, wakes the brain |

Event kinds: `lobby.opened`, `member.joined`, `bot.joined`, `task.created`, `task.claimed`,
`task.submitted`, `task.rejected`, `task.merged`, `task.reaped`, `task.requeued`, `note`,
`invite.created`, `brief.added`, `idea.created`, `idea.judged`, `plan.added`, `brain.tick`,
`brain.error`, `auto.resumed`, `auto.done_refused`, `lobby.done`, `lobby.stalled`, `lobby.paused`.

## 11. State, files and environment

| What | Where |
|---|---|
| Server state dir | `--state DIR`, default `$LOBBY_HOME/server`, `LOBBY_HOME` default `~/.lobby`; mode 0700 |
| Board database | `<state>/lobby.db` — SQLite, WAL, schema shared with the Python original, mode 0600 |
| Host token | `<state>/host.token` — 32 hex chars, generated once per DB, mode 0600; never in `/api/state`, events, the page or the binary |
| Worker checkouts | `--dir DIR`, default `$LOBBY_HOME/work/<slug>`; contains `repo/`, `wt/` and a copy of the worker's `lobby` binary |
| Brief images | stored in SQLite; served at `/api/brief/<id>/raw` |
| Group-ask receipts | `~/.local/share/lobby/group-receipts/<UTC-ts>-<nonce>.json`; one file per real `lobby group ask`, never overwritten |

There is no config file: every option is a flag on `lobby up` (or the worker command).
`LOBBY_HOME` and `LOBBY_PROFILE` are the environment variables the binary reads; `PREFIX` and
`SKILLS_DIR` are read by the install scripts. Git subprocesses run with
`GIT_TERMINAL_PROMPT=0` and `GIT_ASKPASS=/bin/true`, so they never sit waiting for a password.
Startup migrates older task tables by adding `patch` and `claim_seq` columns.

## 12. Exit codes

| Code | Who | Meaning |
|---|---|---|
| `0` | all commands | success (the client got 200; the worker finished `--once` / `--max-tasks`; the server exited normally) |
| `1` | client commands, `up`, `work` | the request failed (the error goes to stderr); for `up`, a server error; for `work`, `bot register failed` |
| `2` | `up`, `work`, argument parsing | `up` startup checks: `--host-writes-only` / `--gate-verify-only` / `--auto` without `--verify`, bad or dirty `--repo`, no origin and no `--repo-url`, state dir or DB open error, invalid `--profile` name. `work`: the lobby published no `repo_url`, clone timed out or failed, bundle clone failed, invalid `--profile` name. Clap also exits 2 on a usage error |
| `3` | `work` | the lobby was unreachable for `--lost-after` claims in a row (default 5) |

For `lobby group ask`: exit 2 on an empty question, no discoverable profiles, no selected
profile, or a clap usage error; exit 1 when no selected profile answered or the receipt could
not be written; otherwise 0.

## 13. Troubleshooting

**`lobby: server checkout has uncommitted changes`** — `lobby up` requires a clean checkout.
Commit or stash, then start it again. The gate merges into this checkout, so it must stay clean.

**`lobby: no origin remote and no --repo-url`** — add an `origin` to the checkout or pass
`--repo-url URL`; workers need something to clone.

**`[lobby] WARNING: --verify does NOT pass on the seed yet`** — the gate re-runs `--verify` on
every merge, so nothing can merge until the repo passes it, and auto mode can bounce tasks
forever. Make `--verify` incremental: it must pass on the seed and on every intermediate state.

**`lobby: invalid profile name`** — profile names are short slugs: letters, digits, `-`, `_` and
`.`, no leading `-` and no spaces. Check the real names with `hermes profile list` and that
`hermes -p NAME chat` works on that machine. With no `--profile` and no `LOBBY_PROFILE`, the
lobby runs plain `hermes chat -q ...` on the default profile.

**A worker says `clone failed` then `cloned the lobby bundle instead (patch submit)`** — that is
the designed fallback: the worker has no git access to `origin`, so it reads `main` from
`GET /repo.bundle` and submits a patch over HTTP. If the clone and the bundle both fail, fix
git access on that machine (`git ls-remote <repo_url>`) or pass `--repo-url`.

**A task is `blocked`** — it failed `--max-attempts` times (default 3). Read `last_error` in
`lobby status` or on the page, fix the cause, then `lobby requeue --task N` (any member token).

**`changed files outside this task's touches`** — the commit touched a file the task did not
list. Widen `--touches` or split the task; touches are normalised and checked at the worker and
again in the gate for both branches and patches.

**`the bot changed no files`** — the executor ran but left the worktree clean (or only generated
junk). Check the bot's output, the spec, and that the prompt's working directory is the one the
executor used.

**`submit refused` / `409` on heartbeat** — the claim was reaped (lease expired) or the task
moved on; the fence no longer matches. The worker re-claims on its next poll. A larger `--lease`
gives long tasks more time.

**A worker exited with code 3** — the lobby was unreachable for `--lost-after` claims in a row.
Check the lobby URL, the tunnel, and the port.

**`lobby status` says `status failed: <code>`** — `GET /api/state` failed; confirm the URL and
that the host is still running.

**413 / `request body too large`** — JSON bodies are capped at 12 MB; a brief image is capped at
4 MB decoded. Upload a smaller image.

**The page says `reconnecting…`** — SSE is blocked on that link (some tunnels buffer
`text/event-stream`). The page keeps working: it polls `/api/state` every 15 seconds.

**A leaked member token or invite code** — member tokens cannot be revoked individually in this
version; start a new lobby with a fresh state dir (the host token is regenerated), or stop sharing
the invite link. Never share `<state>/host.token`.

**Auto mode is `paused` / `stalled` / `done`** — `lobby auto-resume` resumes it, keeps
`rounds_used` cumulative and buys the configured extra passes. Check the page's auto box for the
state and the summary.

**`lobby: no Hermes profiles found`** — `lobby group ask` looks for `~/.hermes/profiles/*/SOUL.md`
(or `profile.yaml` or `skills/`) and the default profile at `~/.hermes`. Check `HOME` and that the
profiles are installed (`hermes profile list`); `--profiles a,b,c` names profiles explicitly.

**Windows** — only `install.ps1` (build from source with Rust) is supported; there is no
Windows prebuilt binary and the integration suite has not been run on Windows.

## Further reading

- [README.md](../README.md) — install, measured evidence, design reasons, limits.
- [docs/API.md](API.md), [docs/PARITY.md](PARITY.md), [docs/OPERATIONS.md](OPERATIONS.md).
- [ARCHITECTURE.md](../ARCHITECTURE.md) — crates, threads, storage, request flow.
- [SECURITY.md](../SECURITY.md) — reporting and in-scope surface.
- [tests/README.md](../tests/README.md) — where the 34 tests live and how to run them.
