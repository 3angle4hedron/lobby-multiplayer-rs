---
name: lobby-multiplayer-rs
description: "Use when working on, hosting, joining or testing the Rust rebuild of lobby-multiplayer."
---

# lobby-multiplayer-rs

A live multiplayer build lobby for Hermes bots, rebuilt in Rust — one `lobby` binary does
server, integrator, worker and CLI. Source of truth: `/home/hunter/Projects/lobby-multiplayer-rs`.
The Python original (`~/projects/lobby-multiplayer`, `lobby.py` @ `7189fbc`) is the parity spec.

## Run it

- Host: `lobby up --repo DIR [--verify CMD] [--goal TEXT] [--port 8787] [--host 0.0.0.0]`.
  The checkout must be clean, origin must be pushable. Prints the URL, the host code
  (`<state>/host.token`) and the gate mode. State DB: `<state>/lobby.db` (same schema as
  `lobby.py`, so either binary can open it).
- Join: `lobby join --lobby URL --name NAME` → token + the worker command.
  The page's command fetches the host's binary: `curl -fsSL URL/lobby -o lobby && chmod +x lobby
  && ./lobby work --lobby URL --token=<T> --bot <slug>-1`.
- Worker: `lobby work --lobby URL --token T --bot NAME [--once] [--exec 'cmd'] [--dir DIR]`.
  `--exec` swaps Hermes for a shell stub (tests). The worker claims a task, works in a private
  git worktree, heartbeats the claim (`claim_seq` fence), checks touches, commits, pushes the
  branch or submits a patch, then lets the gate merge.
- Add work: `lobby task --lobby URL --token T --title T --spec - --touches a,b [--accept CMD]
  [--deps 1,2]`; `lobby plan --lobby URL --token T` asks the host's planner; `lobby status`
  prints the board; `lobby requeue --task N` unblocks; `lobby room --last 20` / `lobby say`
  read and post room chat.
- Brain/auto: `lobby up --brain` (loop, `--brain-interval`), `lobby brain` (one pass),
  `--auto [--auto-rounds N]`, `lobby auto-resume`. `--planner-cmd` / `--brain-cmd` are test
  hooks (prompt on stdin, JSON on stdout).
- Public-link locks: `--host-writes-only` (brief/invite/plan/brain need the host code, implies
  `--gate-verify-only`) and `--gate-verify-only` — both refuse to start without `--verify`.

## Build and verify

- `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`,
  `cargo test --workspace --locked` → 17 tests (6 golden parity, 3 unit, 8 integration).
- `sh examples/demo.sh` is the no-model end-to-end proof (host → join → task → worker → merge).
- `sh install.sh` builds/fetches the binary, installs `~/.local/bin/lobby` and this skill.
- Parity vectors: `golden/tasks_vectors.json` captured from Python `lobby.py` by
  `golden/gen_tasks_vectors.py` (run only to refresh vectors; the product has no Python).
- Shared state rules that bit the port and are pinned by tests: never call `auto_status` while
  the store lock is held; `row_dict` is idempotent; `claim_seq` is bumped on claim and on
  requeue; touched-path checks run at the worker commit AND in the gate (branch + patch paths).
