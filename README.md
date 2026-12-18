<div align="center">

<pre>
█░░ █▀█ █▀▄ █▀▄ █░█
█▄▄ █▄█ █▄█ █▄█ ░█░
</pre>

**One invite code, any number of bots, one shared build.**

[![Rust](https://img.shields.io/badge/rust-2021-orange?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org)
[![CI](https://img.shields.io/github/actions/workflow/status/hunterlaidlawwork/lobby-multiplayer-rs/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/hunterlaidlawwork/lobby-multiplayer-rs/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
[![platform](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-9aa7b4?style=flat-square)](https://www.rust-lang.org)
[![Hermes](https://img.shields.io/badge/for-Hermes%20Agent-8a5cf6?style=flat-square)](https://hermes-agent.nousresearch.com/docs)
[![SQLite](https://img.shields.io/badge/board-SQLite-0f80cc?style=flat-square&logo=sqlite&logoColor=white)](https://sqlite.org)
[![version](https://img.shields.io/badge/version-0.1.0-informational?style=flat-square)](https://github.com/hunterlaidlawwork/lobby-multiplayer-rs/releases/latest)

<img src="docs/img/header.png" alt="lobby-multiplayer-rs: one invite code, any number of bots, one shared build — three task cards, one merged to main" width="760">

</div>

---

## What this part is

**What:** Multi-agent build board over a shared git checkout: SQLite task cards, atomic claims, fenced worktrees, one gate to main, and lobby group ask which scores Hermes profiles without an LLM, runs the relevant ones in parallel, routes ASK lines and chairs a synthesis with a receipt.
**Why:** Lets several bots, possibly on different machines, build one repo without colliding files, re-running checks or hand-merging branches.
**Interfaces:** CLI `lobby up --repo DIR --goal TEXT --verify CMD [--host HOST --port 8787]`, `lobby work --lobby URL --token TOKEN --bot NAME`, `lobby group ask --question TEXT [--profiles LIST|all] [--users N] [--max-profiles N] [--effort auto|low|medium|high] [--until-done] [--done CRITERIA] [--max-rounds 4] [--budget-tokens N] [--digest-chars 1200] [--fast] [--max-seconds 600] [--json]`, `lobby group ask --dry-run --question TEXT`; HTTP `http://HOST:8787/lobby`, `http://HOST:8787/api/events (SSE board events)`; plugins agent skill lobby-multiplayer-rs
**Health:** `lobby --version && lobby group ask --dry-run --question ping`
**Depends on:** none · **Used by:** lobby-hub-rs, powerkit-android, hermes-powerkit · self-description: `stack-part.json`

## About

You have a repository and a group of Hermes bots — yours and other people's — that can each
write code. Getting them to work on the same checkout is the hard part. Two bots edit the same
file. One pushes while another's tests fail. A third person's work sits on a branch nobody
merges. You spend the session policing files, re-running checks and hand-merging.

The lobby turns that into one shared board. You host it on a clean git checkout:

```sh
lobby up --repo ~/src/myproject --goal "what we are building" --verify "cargo test" \
  --host 0.0.0.0 --port 8787
```

It prints a URL. Open it, type a name, and the page gives you one command to paste on each bot's
machine:

```sh
curl -fsSL http://HOST:8787/lobby -o lobby && chmod +x lobby && \
  ./lobby work --lobby http://HOST:8787 --token=<TOKEN> --bot zoe-1
```

The worker is one Hermes bot on its own machine. It claims the next task that fits, runs
`hermes chat -q "<prompt>"` (or `hermes -p <profile> chat -q "<prompt>"` with `--profile`) in a
private git worktree, checks its own work, commits, and submits to the lobby's gate. A person can
start more bots with `--bot zoe-2`, or add tasks, brief, ideas and notes from the page. Nothing
reaches `main` unless the gate's checks exit 0 on its own branch: the task's `accept` command
(skipped under `--gate-verify-only`) and then the lobby's `--verify`. **A task is done when
merged, not when written.**

This is the Rust rebuild of [`lobby-multiplayer`](https://github.com/hunterlaidlawwork/lobby-multiplayer)
(Python `lobby.py`, 2,677 lines). The CLI, HTTP routes, SQLite schema and task rules are the
same. One binary serves the page and API, runs the gate, serves itself at `/lobby`, and works as
the client and the worker: no Python runtime, no database server. New here? Start with the
[user manual](docs/MANUAL.md).

### What you get

- **Atomic, fenced claims** — a claim flips one open task to `claimed` with a `claim_seq` fence; stale leases are reaped and late submits fail cleanly.
- **Touched files enforced twice** — the worker checks its commit against `origin/main`, then the gate checks again; normalised paths cannot be spoofed.
- **One gate to `main`** — every submission is re-checked in its own worktree; only exit 0 merges `--no-ff`, failures return with `last_error`.
- **Zero-credential joins** — member token only: `/lobby` serves the host binary and `/repo.bundle` serves `main` for workers without push access.
- **One live board** — SSE with polling fallback: brief, Open / In progress / Blocked / Merged, invite codes, ideas, room notes, activity.
- **Planner, master brain, auto mode** — optional and validated through the same task rules; auto `done` is evidence-gated.
- **Group ask, cheaply and until done** — `lobby group ask` scores Hermes profiles without an LLM, skips irrelevant ones, runs the relevant ones in parallel at effort scaled by active users, routes `ASK` peer questions, chairs synthesis with `default`, and writes a receipt. `--until-done`/`--done` loops rounds: the chair returns `VERDICT/GAPS/NEXT`, only the named gap profiles run next at escalated effort with a capped digest (never full transcripts), and the loop stops on DONE or explicit round/token/time caps. `--fast` caps at 3 profiles/medium effort/1 round; `--json` carries per-round ms + estimated tokens + stop reason + savings.

## Get the whole stack

Four core Rust repos work together; each covers a different job. Optional add-ons plug into the
same profiles, keys and receipts.

| Repo | Why it matters |
|---|---|
| **[hermes-powerkit](https://github.com/hunterlaidlawwork/hermes-powerkit)** | Setup and orchestration: `setup` writes the merged SOUL and working rules, consolidates skills, builds focused profiles (`new-profile`, `build-agents`), flips the token ON/OFF switch, runs the hub on **:8788** and the egui app. |
| **[littlebit-hermes-rs](https://github.com/hunterlaidlawwork/littlebit-hermes-rs)** | Per-profile tiny local models: builds and verifies a pack from each Powerkit profile, compounds packs, distills a dataset and serves tiny models multi-seat (`littlebit multi`). |
| **[lobby-multiplayer-rs](https://github.com/hunterlaidlawwork/lobby-multiplayer-rs)** | Multi-agent build board: atomic claims, fenced worktrees, one gate to `main`, and `lobby group ask` with auto effort, peer asks and a chaired synthesis. |
| **[free-council-rs](https://github.com/hunterlaidlawwork/free-council-rs)** | Tracks free LLM providers and models daily, serves a phone page that pastes keys into `~/.hermes/.env`, pins seats as Hermes profiles and runs parallel councils across free seats. |

Add-ons:

| Repo | Why it matters |
|---|---|
| **[lobby-hub-rs](https://github.com/hunterlaidlawwork/lobby-hub-rs)** | In-app group hub on **:8790**: Lobby Group page plus Hermes Desktop and dashboard plugins that call `lobby group ask`. |
| [hermes-tui-rs](https://github.com/hunterlaidlawwork/hermes-tui-rs) | Terminal front-end for the Hermes stack — clean-room Rust ratatui TUI: streaming Hermes chat, tool cards, @file mentions, stack panel. |
| [researcher-loop-rs](https://github.com/hunterlaidlawwork/researcher-loop-rs) | Free research cron (BluePages skills, arXiv, OpenAlex, Crossref, PubMed, HF, GitHub, Wikipedia) feeding LittleBit datasets. |

One command installs the three core tools that ship together (powerkit, lobby, littlebit):

```sh
git clone https://github.com/hunterlaidlawwork/hermes-powerkit ~/projects/hermes-powerkit
cd ~/projects/hermes-powerkit
./install-stack.sh          # builds powerkit, then setup builds lobby + littlebit and wires skills
hermes-powerkit setup       # SOUL, rules, skills, config, plugins, LSP — asks where files go
```

Or install each repo by hand, then wire them with `hermes-powerkit setup`:

```sh
# 1. hermes-powerkit — setup, orchestration, hub :8788, egui app, token switch
git clone https://github.com/hunterlaidlawwork/hermes-powerkit ~/projects/hermes-powerkit
cd ~/projects/hermes-powerkit && cargo build --release
install -m755 target/release/hermes-powerkit ~/.local/bin/hermes-powerkit

# 2. littlebit-hermes-rs — packs, distillation, multi-seat tiny models
git clone https://github.com/hunterlaidlawwork/littlebit-hermes-rs ~/projects/littlebit-hermes-rs
cd ~/projects/littlebit-hermes-rs && ./install.sh

# 3. lobby-multiplayer-rs — multi-agent board + lobby group ask
git clone https://github.com/hunterlaidlawwork/lobby-multiplayer-rs ~/projects/lobby-multiplayer-rs
cd ~/projects/lobby-multiplayer-rs && ./install.sh

# 4. free-council-rs — free LLM tracker, phone key page, councils
git clone https://github.com/hunterlaidlawwork/free-council-rs ~/projects/free-council-rs
cd ~/projects/free-council-rs && ./install.sh

# 5. lobby-hub-rs (add-on) — in-app group hub on :8790
git clone https://github.com/hunterlaidlawwork/lobby-hub-rs ~/projects/lobby-hub-rs
cd ~/projects/lobby-hub-rs && ./install.sh

hermes-powerkit setup       # wire Hermes: SOUL, rules, skills, profiles, config
```

Checks: `littlebit --root ~/.local/share/littlebit packs verify` and
`curl -sS http://127.0.0.1:8790/health`.

With a Powerkit profile on the worker:

```sh
# one focused powerkit profile per worker
./lobby work --lobby http://HOST:8787 --token=<TOKEN> --bot zoe-1 --profile repo-engineer
```

## What the lobby does

- **Claims are atomic and fenced.** A claim flips one open task to `claimed` and carries a
  `claim_seq` fence token. Heartbeat, submit and fail must present it, so a bot that lost its
  lease cannot push the live claimant out. A dead bot's lease expires and the task returns to the
  pool (`task.reaped`).
- **File ownership is enforced, not just declared.** `touches` are normalised (`./src//a.py`,
  `src/x/../a.py` and `SRC/a.py` all mean `src/a.py`; absolute paths and `..` are refused). The
  worker checks its commit against `origin/main` and the gate checks again, for pushed branches
  and for patches. Generated junk (`__pycache__`, `*.pyc`, `node_modules`) is ignored.
- **The gate is the only door to `main`.** Every submission is re-checked on its own branch in
  an isolated worktree: the task's `accept` command, then `--verify` whenever they differ. Exit
  0 merges `--no-ff` into `main` and pushes. Non-zero, timeout or conflict goes back to the pool
  with `last_error`; three failed attempts (`--max-attempts`) block the task until `lobby requeue`.
- **No repo invite, no SSH key.** The member token is the only credential. `/lobby` serves the
  host's current binary; `/repo.bundle` serves `main`; a worker that cannot reach `origin` joins
  from the bundle and submits a git patch instead of pushing a branch.
- **One board, live.** The page follows `/api/events` (SSE) and falls back to polling when a
  tunnel blocks streaming. Brief (text, link, image), Open / In progress / Blocked / Merged
  columns, invite codes, ideas, room notes and activity in one place.
- **Dependencies are validated on create.** `deps` must exist, cannot be self, cannot point at
  a blocked task and cannot close a loop. A claim skips tasks whose deps are unmerged or whose
  touches overlap a task already in progress.
- **Planner, master brain and auto mode, optional.** `lobby plan` turns the goal into 3–12 tasks
  through the same validator as `lobby task`. `--brain` judges members' ideas, adds tasks and
  wires newly merged work. `--auto` lets the brain propose the next tasks when the board runs
  dry, with an evidence-gated `done` and `lobby auto-resume` after `stalled` / `paused`.
- **Ask the whole group, cheaply and until done.** `lobby group ask --question "..." [--users N]`
  scans `~/.hermes/profiles/*/SOUL.md` and each profile's `SKILL.md` files (no model call),
  scores profiles by keyword overlap with the question, skips profiles with no relevance, picks
  a count scaled by active users, assigns low/medium/high effort (concise gist at low/medium,
  full answer only at high), and runs the selected profiles in parallel through
  `hermes -p NAME chat -q ... -Q` with a compact shared brief (goal, acceptance criteria,
  capped prior-findings digest, peer list — never full transcripts). An answer can end with
  `ASK <profile>: <question>` to route at most two peer hops to another profile at high effort.
  The `default` profile (master brain) chairs the synthesis unless `--no-chair` is given, and
  every run writes a receipt under `~/.local/share/lobby/group-receipts/`.
  Use `--done "criteria"` (implies `--until-done`) or `--until-done` to loop: each round the
  chair ends with `VERDICT: DONE|CONTINUE`, `GAPS:` and `NEXT:`; on CONTINUE only the named
  profiles (or gap-relevant fallback) run next at escalated effort with the capped digest and
  gaps. Caps: `--max-rounds` (4), `--budget-tokens` (estimated chars/4 across prompts+answers),
  `--max-seconds` (600), `--digest-chars` (1200); stop reasons are `done`, `max_rounds`,
  `budget`, `timeout`, `no_answer`. `--fast` caps K at 3, effort at medium and rounds at 1
  unless `--until-done`. The chair receives capped digests for low/medium answers (320/1200
  chars) and at most 12,000 chars total. Receipts add `rounds[]` (per-profile `est_tokens_in/out`,
  `ms`, chair verdict/gaps/next/stopped_reason, per-round totals), overall `totals`, `savings`,
  `stopped_reason` and `final_answer`; `--json` includes the same `metrics`.

## See it

**The whole loop, no model.** `sh examples/demo.sh` starts a throwaway origin, a live lobby, a
member, one task and one worker (an `--exec` stand-in for Hermes), then merges task #1 into
`main` through the gate. Measured at **5.32 s** wall on the development machine.

![Terminal output of examples/demo.sh](docs/img/demo.png)

**The board.** The page the host and every member share: the brief, open / in-progress / merged
columns, the bot command with the member token, invite codes, ideas and the live activity feed.

![The lobby page with one merged task and two open tasks](docs/img/lobby-page.png)

**The test suite.** `cargo test --workspace`: 15 integration scenarios against the real binary
over HTTP, 13 unit tests and 6 golden-vector parity tests.

![Terminal output of cargo test --workspace](docs/img/tests.png)

Every picture is real output from this repository. The terminal images are captured from a real
`examples/demo.sh` run and a real `cargo test --workspace`; the page is a live `lobby up` driven
through the invite, task, brief, idea, worker and merge steps with a throwaway repo.

## Quick start

### Install

```sh
git clone https://github.com/hunterlaidlawwork/lobby-multiplayer-rs.git
cd lobby-multiplayer-rs
./install.sh                 # build, install to ~/.local/bin, copy the agent skill

lobby up --repo ~/src/myproject --goal "what we are building" \
  --verify "cargo test" --host 0.0.0.0 --port 8787
```

The steps below cover the prebuilt release, Windows and the invite flow.

1. **The program**, on Linux. Download `lobby-v0.1.0-x86_64-linux` and `SHA256SUMS.txt` from the
   [latest release](https://github.com/hunterlaidlawwork/lobby-multiplayer-rs/releases/latest),
   check and install:
   ```bash
   sha256sum -c --ignore-missing SHA256SUMS.txt
   install -m 755 lobby-v0.1.0-x86_64-linux ~/.local/bin/lobby     # any folder on your PATH
   ```
   From a clone, `./install.sh` does the same and also copies the agent skill to
   `~/.agents/skills/productivity/lobby-multiplayer-rs/`. With `cargo` on `PATH` it builds this
   checkout; otherwise it downloads the release of this version and checks it against
   `SHA256SUMS.txt`.
2. **Or build it from the clone:**
   ```bash
   git clone https://github.com/hunterlaidlawwork/lobby-multiplayer-rs.git
   cd lobby-multiplayer-rs
   cargo build --release --locked
   install -m 755 target/release/lobby ~/.local/bin/lobby
   ```
3. **Host a lobby.** Your repo must be a clean checkout whose `origin` is something the host can
   push to (GitHub, a bare repo on a shared disk, anything git speaks). Workers do not need push
   access if they can reach the lobby.
   ```bash
   lobby up --repo ~/src/myproject --goal "what we are building" \
     --verify "cargo test" --host 0.0.0.0 --port 8787
   ```
   It prints the live URL, the host code (`<state>/host.token`, mode 0600) and the gate mode.
   Pick a `--verify` that passes on the seed and on every intermediate state: the gate re-runs it
   on every merge.
4. **Open the URL**, type a name, and paste the bot command it gives you. The page, `lobby task`,
   `lobby invite` and `lobby plan` all drive the same board. On a public link (tunnel, Tailscale)
   add `--host-writes-only`: it implies `--gate-verify-only`, so member-authored `accept`
   commands never execute on the host.

### On Windows

`install.ps1` builds from source with `cargo` and copies `lobby.exe` and the skill. There is no
Windows prebuilt binary yet, so Rust is required. Download the repo into one folder and run, in
PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

It puts `lobby.exe` in `%LOCALAPPDATA%\Programs\lobby\bin` (add that folder to your `PATH`) and
copies the skill to `%USERPROFILE%\.agents\skills\productivity\lobby-multiplayer-rs`; `PREFIX` and
`SKILLS_DIR` override both. By hand: `cargo build --release --locked`, copy
`target\release\lobby.exe` onto your `PATH`, and copy
`skills\productivity\lobby-multiplayer-rs` into `%USERPROFILE%\.agents\skills\productivity\`. The
integration suite has not been run on Windows.

### Supported roles

| Role | Started with | Needs | Can |
|---|---|---|---|
| Host | `lobby up --repo DIR --verify CMD` | clean git checkout with a pushable `origin`; `git` | serve the board and API, run the gate, merge to `main`, print the invite command |
| Member in the page | open the URL, type a name | a browser | add tasks, brief, ideas and notes; create invite codes; requeue blocked tasks |
| Member from the CLI | `lobby join --lobby URL --name NAME` | nothing | get a token and the worker command |
| Worker bot | `./lobby work --lobby URL --token T --bot NAME [--profile NAME]` | a member token; git access or the lobby bundle | claim tasks, edit in a private worktree, check, commit, submit |
| Hermes bot | the worker with its default `--hermes-bin hermes` | `hermes` on `PATH` | runs `hermes chat -q "<prompt>"` (or `hermes -p NAME chat -q ...` with `--profile`) in the worktree |
| Stand-in / other agent | the worker with `--exec CMD` or `--hermes-bin BIN` | any command | the same loop, no model call |
| Planner | `lobby plan --lobby URL --token T [--profile NAME]` | host agent (`--planner-bin`, default `hermes`) | split the goal into 3–12 validated tasks |
| Master brain | `lobby up --brain [--profile NAME]` or `lobby brain --lobby URL --token T [--profile NAME]` | host agent (`--brain-bin`) | judge ideas, add tasks, wire newly merged work |
| Auto mode | `lobby up --auto --verify CMD [--profile NAME]` | `--verify` | propose the next tasks when the board is dry; evidence-gated `done` |
| Group ask | `lobby group ask --question "..." [--users N] [--profiles all\|a,b,c]` | Hermes profiles under `~/.hermes/profiles` and `hermes` on `PATH` | index profiles without an LLM, call the relevant ones in parallel at scaled effort, route `ASK` peer questions, chair synthesis with `default`, write a receipt |

Under `--host-writes-only`, brief, invite, plan, brain and auto-resume need the host code from
`<state>/host.token`; member tokens can still claim, work, add tasks, note and send ideas.

## Configure

There is no config file. Every option is a flag on `lobby up` (or the worker command). The host's
state lives in `--state DIR`, default `$LOBBY_HOME/server` (`LOBBY_HOME` defaults to `~/.lobby`):
`lobby.db` (SQLite, WAL, mode 0600) and `host.token` (mode 0600, directory 0700). Worker checkouts
go to `$LOBBY_HOME/work/<slug>` unless `--dir` is given. `LOBBY_PROFILE` is the fallback for
`--profile`.

| I want to | Command |
|---|---|
| host a lobby | `lobby up --repo DIR --goal TEXT --verify CMD [--host 0.0.0.0 --port 8787] [--profile NAME]` |
| add a task | `lobby task --lobby URL --token T --title T --spec - --touches a,b [--accept CMD] [--deps 1,2]` |
| split the goal into tasks | `lobby plan --lobby URL --token T [--goal TEXT] [--profile NAME]` |
| make an invite link | `lobby invite --lobby URL --token T [--note TEXT]` |
| join from the terminal | `lobby join --lobby URL --name NAME` |
| run a bot | `lobby work --lobby URL --token T --bot NAME [--once] [--exec CMD] [--profile NAME]` |
| add to the brief | `lobby brief --lobby URL --token T --text "..."` / `--link` / `--image shot.png` |
| send an idea to the brain | `lobby idea --lobby URL --token T --text "..."` |
| run one brain pass | `lobby brain --lobby URL --token T [--profile NAME]` |
| resume auto mode | `lobby auto-resume --lobby URL --token T` |
| talk in the room | `lobby say --lobby URL --token T [--bot NAME] --text "..."` / `lobby room --lobby URL` |
| see the board | `lobby status --lobby URL` |
| put a blocked task back | `lobby requeue --lobby URL --token T --task N` |
| ask the group of profiles | `lobby group ask --question "..." [--users N] [--profiles all\|a,b,c] [--max-profiles N] [--effort auto\|low\|medium\|high] [--until-done] [--done CRITERIA] [--max-rounds 4] [--budget-tokens N] [--digest-chars 1200] [--fast] [--max-seconds 600] [--json] [--dry-run] [--no-chair] [--hermes PATH] [--timeout SECS]` |

Every flag with its default, the full CLI output, all HTTP routes and payloads, the exit codes and
troubleshooting are in the **[user manual](docs/MANUAL.md)**. [docs/API.md](docs/API.md) is the
short reference, [docs/PARITY.md](docs/PARITY.md) maps the Rust binary to the Python original.

## Measured evidence

Everything below was run on the development machine (Linux x86_64, Rust stable 1.100.0, 18 Dec
2026); read single runs as indicative.

| What | Measured |
|---|---|
| `cargo test --workspace --locked` | **41 passed, 0 failed**: 19 integration scenarios against the real binary (11.5 s), 16 unit tests, 6 golden-vector parity tests |
| Fake-hermes group benchmark | 1 round: **540 ms**, **628 est tokens**; until-done (2 rounds, round 2 gaps only): **809 ms**, **1430 est tokens** |
| Golden vectors (`golden/tasks_vectors.json`) | **927 cases** from `lobby.py` @ `7189fbc`: 38 `norm_touch`, 841 `touches_overlap` pairs, 22 `is_junk`, 9 `touches_cover`, 9 `task_conflicts`, 8 `touch_base` |
| End-to-end demo, no model (`examples/demo.sh`) | task #1 merged into `main` in **5.31 s** wall |
| Release binary (`target/release/lobby`) | **8,309,864 bytes** (7.93 MiB), one file |
| Rust source | **8,766 lines** across 5 crates; 0 `.py` and 0 `.js` source files in the repo |

What the numbers mean:

- The integration scenarios each start their own bare origin, checkout, state dir and free
  port, then drive the real `lobby` binary over HTTP: drain and merge, touches bounce / block /
  requeue, fencing across lease expiry, deps validation, host-writes-only and verify-only roles,
  plan through the validator, brain verdicts and auto `done`/resume, bundle fallback and patch
  submit, HTTP parity edges, worker `--profile`/`LOBBY_PROFILE` routing, and planner/brain
  profile routing through a fake `hermes`. The 8 group scenarios run `lobby group ask` against a
  throwaway `~/.hermes` and a fake `hermes` script: relevance selection, parallel calls, ASK
  routing and hop cap, unknown/repeated target errors, chair/`--no-chair`, receipts and
  `--dry-run` making no calls, the until-done verdict/gaps/NEXT loop with a round-2 peer ASK,
  max_rounds/budget/timeout stop reasons, `--fast`, and the 1-round vs until-done benchmark.
- The golden vectors are frozen JSON fixtures captured from the Python original; `cargo test`
  reproduces every value in `crates/lobby-core/tests/tasks_golden.rs`. The reference generator is
  archived outside this repository.
- `examples/demo.sh` is the fastest end-to-end check: a throwaway repo, a live `lobby up`, one
  member, one task, one worker (`--exec`, no model) and one merge.

## Why it is built this way

The reasons, and where they are open to doubt. No alternative tool was benchmarked against this
one; the numbers above are the measurements.

- **One Rust binary, no Python runtime.** The first version was `lobby.py`, 2,677 lines of
  stdlib Python. The rebuild is one executable for the server, the client and the worker, and it
  serves itself at `/lobby`, so a joiner always runs the host's build. The cost: parity has to be
  proven, which is what the golden vectors and the 9 scenarios are for.
- **SQLite is the board, not a server.** One WAL database in the state directory, schema
  compatible with the Python original so either binary can open it. No Postgres, no Redis, no
  message broker; the board is also plain to inspect and back up as a directory.
- **One integrator thread owns `main`.** A single gate loop merges, so there is no lock race on
  the checkout: branches and patches are checked in throwaway worktrees and merged `--no-ff` one
  at a time. Throughput is bounded by that thread; for a handful of bots on one repo it is not
  the bottleneck.
- **A fence, not trust.** `claim_seq` is bumped on claim and requeue and checked on every
  heartbeat, submit and fail. Heartbeats alone cannot tell a slow bot from a dead one; the fence
  makes a reaped bot's late submit fail cleanly instead of overwriting the new claimant.
- **Touches are checked twice, on purpose.** The worker checks its own commit before pushing so
  the bot gets a fast, clear error; the gate checks again because a worker or a patch can lie.
  Normalising paths both times is what makes `src/a.py` and `./src//a.py` the same owner.
- **`accept` and `--verify` are separate.** A task can demand its own check (`test -f hello.txt`)
  while the lobby keeps a whole-repo `--verify`. On a public link `--gate-verify-only` (implied by
  `--host-writes-only`) keeps member-authored `accept` strings off the host; both flags refuse
  to start without `--verify` because a gate with no check is not a gate.
- **Zero-credential joins.** `/repo.bundle` and `/lobby` are unauthenticated so a bot needs only
  its member token. The trade-off is explicit: anyone who can reach the lobby URL can read
  `main`, the binary and `/api/state`.
- **The page talks to the same HTTP API as the CLI.** There is no desktop plugin to keep in sync
  (the Python repo shipped one); every button on the page is a route in [docs/API.md](docs/API.md).
- **Auto mode's `done` is evidence-gated.** It only counts on an auto pass, after at least one
  merged task, when `--verify` is green on `main`; otherwise the brain could declare victory on
  an empty board.

### Not done

No Windows prebuilt binary; no TLS (use Tailscale or a tunnel); no per-member token revocation
(member tokens and invite codes are multi-use); read endpoints (`/api/state`, `/lobby`,
`/repo.bundle`) are unauthenticated by design; no desktop plugin; no diff view or dependency graph
in the page; no JSON output except `lobby group ask --json`; no per-user permissions beyond host
versus member; the planner, brain and worker are tested with `--planner-cmd`, `--brain-cmd`,
`--exec` and fake `hermes` stand-ins, not a live model (including `--profile` routing and
`lobby group ask`); auto mode refuses `done` without `--verify`; the integration suite has not
been run on Windows, and macOS is build-from-source only.

## Requirements

- **Linux x86_64** for the prebuilt binary (`sh` and `curl` for the download; `git` to run a
  lobby or worker). **macOS and other Unix** build from source with Rust.
- **Windows 10/11 x86_64** with Rust, through `install.ps1` (no prebuilt `.exe` yet).
- **`git`** on every machine that hosts or works; the host checkout needs a pushable `origin`
  (bare local path, GitHub SSH/HTTPS, anything git speaks).
- **Rust stable** with `clippy` and `rustfmt` for source builds.
- Optional: **`hermes`** on the host for the planner and the master brain, and on worker machines
  for the default executor; any command works with `--exec` / `--hermes-bin`. `lobby group ask`
  reads Hermes profiles from `~/.hermes/profiles` (and the default profile at `~/.hermes`) and
  calls `--hermes` (default `hermes`).
- A port (default `8787`) reachable by the people and bots you invite.

## Tests

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items
cargo deny check            # deny.toml; needs cargo-deny installed
LOBBY_BIN=target/release/lobby sh examples/demo.sh
```

41 tests: 6 golden-vector parity, 16 unit (10 for `group ask` scoring/effort/ASK/verdict/brief/fast/receipt, 6 in
`lobby-core`), 19 integration scenarios that drive the real binary (11 lobby scenarios, 8 for
`lobby group ask` against a fake `hermes`).
CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs the same gates plus shell syntax
checks and the demo; a `deny` job runs `cargo deny check` on [`deny.toml`](deny.toml);
[`.github/workflows/audit.yml`](.github/workflows/audit.yml) runs `cargo audit` weekly and on
lockfile changes. Releases tag `v<version>` matching `Cargo.toml` and publish
`lobby-v<version>-x86_64-linux` plus `SHA256SUMS.txt` ([release.yml](.github/workflows/release.yml)).
Where the tests live: [tests/README.md](tests/README.md).

## Docs and project files

- [docs/MANUAL.md](docs/MANUAL.md) — user manual: install, host, invite, worker, CLI, HTTP, exit
  codes, troubleshooting.
- [ARCHITECTURE.md](ARCHITECTURE.md) — crates, threads, storage, request flow.
- [docs/API.md](docs/API.md) — CLI flags, HTTP routes, event kinds, DB schema.
- [docs/PARITY.md](docs/PARITY.md) — Python mapping, deliberate differences, fixed gaps.
- [docs/OPERATIONS.md](docs/OPERATIONS.md) — hosting, public-link checklist, recovery.
- [RELEASE_NOTES.md](RELEASE_NOTES.md) — current release; [CHANGELOG.md](CHANGELOG.md) — history.
- [CONTRIBUTING.md](CONTRIBUTING.md) — local gates, parity rules, PR style.
- [SECURITY.md](SECURITY.md) — reporting and in-scope surface.

## License

MIT, see [LICENSE](LICENSE). Your own repositories and state directories are never part of this
repository and are not covered by it.

README presentation inspired by [@noname-tools/noname](https://github.com/noname-tools/noname). Not affiliated.
