# lobby-multiplayer-rs — port plan (measured 2026-12-18)

Source of truth: `/home/hunter/projects/lobby-multiplayer` @ `7189fbc`
(`skills/lobby-multiplayer/scripts/lobby.py`, 133,917 B, stdlib-only Python 3).

## What the Python is

| file | lines | what |
|---|---:|---|
| `skills/lobby-multiplayer/scripts/lobby.py` | 2,677 | the whole engine: HTTP server + SSE, SQLite task board, claims/leases, integrator gate, master brain/planner/auto loops, worker, CLI |
| `skills/lobby-multiplayer/scripts/attack_lock.py` | 1,246 | 12-scenario adversarial suite — the behavioural spec |
| `plugin/dashboard/plugin_api.py` | 322 | Hermes desktop plugin backend |
| `plugin/desktop/plugin.js` | 437 | Hermes desktop plugin UI |
| `examples/demo.py` | 241 | demo |

`lobby.py` section map (line numbers):
`task rules` 181–262 · `events/SSE` 270–325 · `server core` 326–525 (`claim_task`, `gate_check`,
`integrate`, `integrator_loop`) · `planner` 526–738 · `invites/brief/brain` 739–1096 ·
`http server` 1097–1852 · `cli client` 1853–2210 · `worker` 2210–2525 · `argparse/main` 2526–2677.

## Rust layout — all landed (2026-12-18)

Workspace `crates/`:

| crate | holds | status |
|---|---|---|
| `lobby-core` | task rules (touch normalise/overlap/junk/cover/conflict), board + claims (SQLite via `rusqlite`), lease/reap, snapshots, `App` shared state, subprocess-with-timeout | **done** — 6 golden tests + 3 unit |
| `lobby-gate` | git integration: worktree, `gate_check`, `integrate` (branch + patch), touches enforcement, junk filtering, verify exit-0 rule, `verify_main`, agent worktrees | **done** |
| `lobby-http` | HTTP + SSE server (tiny_http), all routes, invite tokens, host token, brief images, `/lobby` binary, `/repo.bundle`, page | **done** |
| `lobby-brain` | planner / brain / auto loops, JSON extraction, agent-CLI calls, integrator + brain threads | **done** |
| `lobby-cli` | bin `lobby` (`up/join/work/task/plan/invite/brief/idea/brain/auto-resume/note/say/room/requeue/status`) + worker, integration suite | **done** — 8 scenarios |

Parity rule (same as boat-studio-rust): Python output is the golden. `golden/tasks_vectors.json`
is captured from `lobby.py` by `golden/gen_tasks_vectors.py` (38 norm inputs, 841 overlap pairs,
22 junk paths, 9 cover cases, 9 conflict cases, 8 touch_base inputs). `cargo test` reproduces
every value.

Test spec: `attack_lock.py`'s scenarios are ported as Rust integration tests in
`crates/lobby-cli/tests/lobby_it.rs`: drain, touches (worker bounce + requeue + gate-side patch
enforcement), fencing (claim_seq across lease expiry), deps, roles (`--host-writes-only` +
`--gate-verify-only`), plan (through the validator), brain (verdicts, auto done gate, resume),
bundle (fallback clone + patch submit). Each starts its own bare origin + checkout + state dir +
free port and drives the real binary.

Dashboard decision: `plugin/desktop/plugin.js` stays out of this repo — the Rust server serves
the same page (static HTML + fetch/SSE, ported from the Python `PAGE`). The join command now
fetches the host's binary from `/lobby` instead of `lobby.py`.

## Template (Luda's repos)

Shape copied from `hunterlaidlawwork/boat-studio-rust` and LudaLunizz's repos (`the-researcher`,
`slashRepo`): `Cargo.toml` workspace + `rustfmt.toml` + `clippy.toml`; CI = `cargo fmt --all
--check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --workspace
--locked`, `cargo doc` with `RUSTDOCFLAGS=-D warnings`, golden + `sh -n install.sh`; release on
tag == Cargo version, Ubuntu 22.04 build, `SHA256SUMS.txt`, draft → publish; `audit.yml` weekly
`cargo audit`; `install.sh` builds with cargo or fetches the release binary and verifies the
sha256; `skills/lobby-multiplayer-rs/SKILL.md` in the repo, installed by install.sh into
`~/.agents/skills/`; `examples/demo.sh` is the no-model proof.
