# Release notes

## 0.1.0 — 18 Dec 2026

The first Rust rebuild of `lobby-multiplayer`: one `lobby` binary hosts the lobby, serves the
board, gates and merges every task, and runs one Hermes bot. Same CLI, HTTP routes, SQLite
schema and task rules as the Python original (`lobby.py` @ `7189fbc`), with no Python runtime.

- **Host, board and gate in one binary.** `lobby up` serves the page and API, runs the integrator
  thread that re-checks every submission on its own branch, merges `--no-ff` into `main` and
  pushes. `--verify` is re-run on every candidate; a task is done when merged, not when written.
- **Workers.** `lobby work` claims a task, edits in a private git worktree, heartbeats the claim,
  enforces `touches`, commits, and pushes a branch or submits a patch — falling back to the
  lobby's `/repo.bundle` when the git origin is unreachable.
- **Zero-credential join.** `/lobby` serves the host's current binary; `/repo.bundle` serves
  `main`; the page prints the one-line worker command for each member.
- **Planner, master brain, auto mode.** `lobby plan`, `--brain` / `lobby brain`, and `--auto`
  with an evidence-gated `done`, `stalled` / `paused` states and `lobby auto-resume`.
- **Public-link safety.** `--host-writes-only` implies `--gate-verify-only`; both refuse to start
  without `--verify`.
- **Tests.** 18: 9 integration scenarios against the real binary over HTTP, 3 unit tests and 6
  golden-vector parity tests (927 cases from the Python original). `examples/demo.sh` runs the
  whole loop with no model call.

Install (Linux): download `lobby-v0.1.0-x86_64-linux` and `SHA256SUMS.txt` from the release, then

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
install -m 755 lobby-v0.1.0-x86_64-linux ~/.local/bin/lobby
```

From a clone, `./install.sh` builds this checkout with cargo (or downloads and verifies the
release) and installs the agent skill. On Windows, `install.ps1` builds from source with cargo
(no prebuilt Windows binary yet).

Full history in [CHANGELOG.md](CHANGELOG.md).
