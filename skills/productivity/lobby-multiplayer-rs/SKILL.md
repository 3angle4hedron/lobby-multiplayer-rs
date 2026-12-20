---
name: lobby-multiplayer-rs
description: "Use when working on, hosting, joining or testing the Rust rebuild of lobby-multiplayer."
---

# lobby-multiplayer-rs

A live multiplayer build lobby for Hermes bots, rebuilt in Rust — one `lobby` binary does
server, integrator, worker and CLI. Source of truth: this repository.
The Python original (`~/projects/lobby-multiplayer`, `skills/lobby-multiplayer/scripts/lobby.py`
@ `7189fbc`) is the parity spec; the product has no Python runtime.

## Run it

- Host: `lobby up --repo DIR [--verify CMD] [--goal TEXT] [--port 8787] [--host 0.0.0.0]`.
  The checkout must be clean, origin must be pushable. Prints the URL, the host code
  (`<state>/host.token`) and the gate mode. State DB: `<state>/lobby.db` (same schema as
  `lobby.py`, so either binary can open it).
- Join: `lobby join --lobby URL --name NAME` → token + the worker command.
  The page's command fetches the host's binary: `curl -fsSL URL/lobby -o lobby && chmod +x lobby
  && ./lobby work --lobby URL --token=*** --bot <slug>-1`.
- Worker: `lobby work --lobby URL --token T --bot NAME [--once] [--exec 'cmd'] [--dir DIR]
  [--profile NAME]`. `--profile` (or `LOBBY_PROFILE`) routes Hermes as
  `hermes -p NAME chat -q "<prompt>" -Q`. `--exec` swaps Hermes for a shell stub (tests). The
  worker claims a task, works in a private git worktree, heartbeats the claim (`claim_seq`
  fence), checks touches, commits, pushes the branch or submits a patch, then lets the gate merge.
- Git awareness: `lobby git status --repo DIR [--json]` (branch, HEAD, upstream, ahead/behind,
  changed paths with conflict flags, unmerged paths, in-progress operation); `lobby git sync
  --repo DIR [--remote origin] [--branch B] [--json]` is a local-first pull: fetch, keep local
  edits, stash only the paths upstream also changed (`git stash push -u -- <paths>`), fast-forward
  or rebase, pop the stash back and name conflicting paths (local copy stays in the stash; exit 0
  synced/up to date, 1 blocked/conflict, 2 bad repo/fetch). `lobby up` prints the checkout's git
  state and warns when behind; `GET /api/git` (member token) and the page header chip show the
  live state. A worker's non-fast-forward push rebases once on the new `main`; the gate names
  merge/`am` conflict paths and, if `origin/main` moved, merges it and retries the push once —
  on conflict it resets local `main` to `origin/main` and bounces the task.
- Add work: `lobby task --lobby URL --token T --title T --spec - --touches a,b [--accept CMD]
  [--deps 1,2]`; `lobby plan --lobby URL --token T [--profile NAME]` asks the host's planner;
  `lobby status` prints the board; `lobby requeue --task N` unblocks; `lobby room --last 20` /
  `lobby say` read and post room chat.
- Brain/auto (all ON by default, toggleable): `lobby up [--no-planner] [--no-brain] [--no-auto]`
  starts any of the three disabled; `lobby toggles --lobby URL` shows them; `lobby toggle
  planner|brain|auto on|off --lobby URL --token T` switches one at runtime (host token, persisted
  per lobby in meta, applies at once; the page has matching checkboxes and `GET/POST /api/toggles`
  is the raw API). Brain loop every `--brain-interval`; `lobby brain [--profile NAME]` is one
  pass; `--auto-rounds N` caps auto passes; `lobby auto-resume` buys more. `--profile` on `up`
  also routes the planner (`hermes -p NAME ...`); `--planner-cmd` / `--brain-cmd` are test hooks
  (prompt on stdin, JSON on stdout). `--brain` / `--auto` still parse as legacy no-ops.
- Public-link locks: `--host-writes-only` (brief/invite/plan/brain need the host code, implies
  `--gate-verify-only`) and `--gate-verify-only` — both refuse to start without `--verify`.
- Group ask: `lobby group ask --question "..." [--users N] [--profiles all|a,b,c]
  [--max-profiles N] [--effort auto|low|medium|high] [--until-done] [--done CRITERIA]
  [--max-rounds 4] [--budget-tokens 0] [--digest-chars 1200] [--fast] [--max-seconds 600]
  [--json] [--dry-run] [--no-chair] [--hermes PATH] [--timeout SECS]`. Indexes
  `~/.hermes/profiles/*` + default `~/.hermes` once per run (SOUL role + SKILL.md files at
  depth ≤6, no LLM), scores keyword overlap, skips zero-relevance profiles in auto/all mode,
  picks K profiles from `--users` (K = clamp(2 + floor(log2(users)) [+1 strong top], 2,
  min(total, users+2, max-profiles))), runs them in parallel as `hermes -p NAME chat -q ... -Q`
  with a compact shared brief (goal, acceptance criteria, capped digest ≤ `--digest-chars`,
  peers; never full transcripts), routes final `ASK <profile>: <question>` lines at high effort
  (max 2 hops / 2 peer asks; unknown/repeated targets recorded as errors), chairs synthesis
  with `default` (`CHAIR default`) or `--no-chair` deterministic `NO-CHAIR`.
- Until done: `--done "criteria"` implies `--until-done`. Each round the chair ends with
  `VERDICT: DONE|CONTINUE`, `GAPS:` and `NEXT:`. CONTINUE runs only NEXT-named profiles (or
  gap-relevant fallback) at escalated effort with digest+gaps, never full history; peer ASK
  works each round. Stops on DONE or caps (`--max-rounds`, `--budget-tokens` = chars/4 across
  prompts+answers, `--max-seconds`) with `stopped_reason`: done|max_rounds|budget|timeout|
  no_answer. `--fast` = K ≤ 3, effort ≤ medium, 1 round unless `--until-done`. Low/medium
  answers reach the chair as capped digests (320/1200 chars, 12000 total). Receipts add
  `rounds[]` with per-profile ms + `est_tokens_in/out`, chair verdict/gaps/next/stopped_reason,
  per-round totals, overall `totals`/`metrics`/`savings`, `stopped_reason`, `final_answer`;
  `--json` carries metrics and savings. `--dry-run` calls nothing.

## Build and verify

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` → 73 tests (6 golden parity, 34 unit, 3 Rattle core, 30 integration:
  22 lobby incl. 4 git-awareness + 8 group ask against a fake `hermes`). Rattle core:
  `bash rattle/check.sh` (187 pinned vectors on the `TOUCH1` + `GIT1` wires, 1200-case
  differential sweep).
- `RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items` builds the docs clean.
- `LOBBY_BIN=target/release/lobby sh examples/demo.sh` is the no-model end-to-end proof
  (host → join → task → worker → merge).
- `PREFIX=/tmp/lobby-prefix sh install.sh` installs the binary and copies this skill into
  `$HOME/.agents/skills/productivity/lobby-multiplayer-rs/` (`SKILLS_DIR` overrides).
- Parity vectors: `golden/tasks_vectors.json` captured from Python `lobby.py`; frozen JSON vectors live in `golden/`.
- Shared state rules that bit the port and are pinned by tests: never call `auto_status` while
  the store lock is held; `row_dict` is idempotent; `claim_seq` is bumped on claim and on
  requeue; touched-path checks run at the worker commit AND in the gate (branch + patch paths);
  SSE flushes every chunk (tiny_http's default Response buffering stalls an idle stream).
