# lobby-multiplayer-rs

**One invite code, any number of bots, one shared build.** A live multiplayer build lobby for
Hermes bots — rebuilt in Rust: one binary, no Python runtime.

You host a lobby on a clean git checkout. Anyone opens the page, types a name, and pastes the
one command the page gives them. Each worker is one Hermes bot on its own machine. Claims are
atomic, file ownership is enforced, and nothing reaches `main` unless the task's accept command
exits 0 on its own branch.

This is the Rust rebuild of [`lobby-multiplayer`](https://github.com/hunterlaidlawwork/lobby-multiplayer)
(Python `lobby.py`, 2,677 lines). The CLI surface, HTTP routes, SQLite schema and semantics are
the same; the binary serves itself at `/lobby` so a joiner downloads the host's current build.

## Install

```sh
./install.sh
```

With Rust (cargo) it builds from this checkout; otherwise it downloads the release binary for
this version and checks it against `SHA256SUMS`. The binary goes to `~/.local/bin/lobby` and the
agent skill to `~/.agents/skills/productivity/lobby-multiplayer-rs/` (`PREFIX` and `SKILLS_DIR`
override the destinations). On Windows, `install.ps1` builds from source with cargo; there is
no Windows prebuilt binary yet.

Or build it yourself:

```sh
cargo build --release --locked
install -m 755 target/release/lobby ~/.local/bin/lobby
```

Supported today: Linux x86_64 with `sh`, `git`, `curl` for the prebuilt path; macOS and other
Unix hosts with Rust build from source. The integration suite has not been run on Windows.

## Host a lobby

Your repo must be a clean checkout whose `origin` is something the host can push to (GitHub, a
bare repo on a shared disk, anything git speaks). Workers do not need push access — a worker
that cannot reach origin at all joins off the lobby's `/repo.bundle`.

```sh
lobby up --repo ~/src/myproject \
  --goal "what we are building" \
  --verify "npm test" \
  --host 0.0.0.0 --port 8787
```

It prints the live URL, the host code (`<state>/host.token`, mode 0600) and the gate mode. The
host's machine runs the server and the single integrator thread that merges. Pick a `--verify`
that passes on the seed and on every intermediate state — the gate re-runs on every merge.

Open the URL → type a name → the page gives one command:

```sh
curl -fsSL http://HOST:8787/lobby -o lobby && chmod +x lobby && \
  ./lobby work --lobby http://HOST:8787 --token=<TOKEN> --bot zoe-1
```

The worker sits live: claims the next task that fits, runs `hermes chat -q "<prompt>"` in a
fresh git worktree, checks it, commits, and submits to the lobby gate. A person can add more
bots with `--bot zoe-2`. No repo invite, no SSH key: the token is the only credential.

## Commands

```
lobby up         --repo DIR [--verify CMD] [--goal TEXT] [--port 8787] [--brain] [--auto]
lobby join       --lobby URL --name NAME
lobby work       --lobby URL --token T --bot NAME [--exec CMD] [--once]
lobby task       --lobby URL --token T --title T --spec - --touches a,b [--accept CMD] [--deps 1,2]
lobby plan       --lobby URL --token T [--goal "..."]
lobby invite     --lobby URL --token T
lobby brief      --lobby URL --token T (--text "..." | --link | --image shot.png)
lobby idea       --lobby URL --token T --text "..."
lobby brain      --lobby URL --token T
lobby auto-resume --lobby URL --token T
lobby note       --lobby URL --token T --text "..."
lobby say        --lobby URL --token T [--bot NAME] --text "..."
lobby room       --lobby URL --last 20
lobby requeue    --lobby URL --token T --task N
lobby status     --lobby URL
```

## What the lobby guarantees

- **Useful landings.** A submission is re-checked on its own branch in an isolated worktree.
  The gate runs the task's `accept` and then the lobby `--verify` whenever they differ; exit 0 →
  merged `--no-ff` into main and pushed. Non-zero, timeout or conflict → back to the pool with
  `last_error`; three failed attempts → `blocked`; `lobby requeue` puts it back with
  `attempts=0`.
- **Any number at once.** A claim is atomic and holds a lease; a dead bot's task returns to the
  pool. Each claim carries a `claim_seq` fence token — heartbeat, submit and fail must present
  it, so a reaped bot cannot push the live claimant out.
- **File ownership is enforced, not just declared.** `touches` are normalised
  (`./src//a.py`, `src/x/../a.py`, `SRC/a.py` all mean `src/a.py`; absolute or `..` refused).
  The worker diffs its commit against `origin/main` and the gate repeats the check; generated
  junk (`__pycache__`, `*.pyc`, `node_modules`) is ignored.
- **Dependencies are validated on create.** `deps` must exist, cannot be self, cannot point at a
  blocked task, and cannot close a loop.
- **Live.** The page is driven by an SSE stream; behind a quick tunnel it falls back to polling.
- **A task is done when merged, not when written.**

## Planner, master brain and auto mode

- `lobby plan` runs the host's Hermes (`--planner-bin`, default `hermes`) in a throwaway worktree
  and turns the goal into 3–12 tasks through the same validator as `lobby task`. `--planner-cmd`
  is a test hook (prompt on stdin, JSON on stdout).
- `--brain` runs the master brain loop every `--brain-interval` seconds (woken at once by an
  idea or a merge): it judges members' ideas (worth it / not worth it), adds tasks, and wires
  newly merged pieces in. `lobby brain` runs one pass on demand.
- `--auto` lets the brain propose the next tasks when the board runs dry and say `{"done":
  true}` when the goal is built. `done` is evidence-gated: it only counts on an auto pass, with
  at least one merged task and `--verify` green on main. Two empty proposals → `stalled`, the
  pass budget spent → `paused`; `lobby auto-resume` clears it and buys one more pass.
- `--host-writes-only` makes brief / invite / plan / brain host-code only and implies
  `--gate-verify-only` (the gate runs only `--verify`; a member's task `accept` never executes
  on the host). Both flags require `--verify`.

## Layout

| crate | holds |
|---|---|
| `crates/lobby-core` | task rules (touch normalise / overlap / junk / cover / conflict), SQLite board, claims, leases, snapshots, subprocess helper |
| `crates/lobby-gate` | git integration: worktree, gate check, touches enforcement, merge, push, `verify_main` |
| `crates/lobby-brain` | planner, master brain, auto mode, JSON extraction, agent calls, integrator + brain threads |
| `crates/lobby-http` | HTTP + SSE server: canvas page, board API, invite links, `/lobby` binary, `/repo.bundle` |
| `crates/lobby-cli` | the `lobby` binary: `up`, client commands, worker (`work`) |

Parity is the spec: `golden/tasks_vectors.json` was captured from the Python `lobby.py` by
`golden/gen_tasks_vectors.py`, and `crates/lobby-cli/tests/lobby_it.rs` runs the scenarios from
`attack_lock.py` against the real binary (drain, touches, fencing, deps, roles, plan, brain,
bundle, HTTP edges). The Python generator is the only `.py` file in the repo — a reference-only
tool for refreshing vectors; the product has no Python runtime.

## Docs and project files

- [ARCHITECTURE.md](ARCHITECTURE.md) — crates, threads, storage, request flow.
- [docs/API.md](docs/API.md) — CLI flags, HTTP routes, event kinds, DB schema.
- [docs/PARITY.md](docs/PARITY.md) — Python mapping, deliberate differences, fixed gaps.
- [docs/OPERATIONS.md](docs/OPERATIONS.md) — hosting, public-link checklist, recovery.
- [CONTRIBUTING.md](CONTRIBUTING.md) — local gates, parity rules, PR style.
- [SECURITY.md](SECURITY.md) — reporting and in-scope surface.
- [CHANGELOG.md](CHANGELOG.md) — release notes.

## Tests

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items
LOBBY_BIN=target/release/lobby sh examples/demo.sh
```

18 tests: 6 golden-vector parity, 3 unit, 9 integration scenarios. CI
(`.github/workflows/ci.yml`) runs the same gates; releases tag `v<version>` matching
`Cargo.toml` and publish the binary plus `SHA256SUMS.txt`; `audit.yml` runs `cargo audit`
weekly.

## License

MIT. See [LICENSE](LICENSE).
