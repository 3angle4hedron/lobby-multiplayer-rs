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

## Rust layout

Workspace `crates/`:

| crate | holds | status |
|---|---|---|
| `lobby-core` | task rules (touch normalise/overlap/junk/cover/conflict), board + claims (SQLite via `rusqlite`), lease/reap, snapshots | **tasks done** (9 tests vs golden) |
| `lobby-gate` | git integration: worktree, `gate_check`, `integrate`, junk filtering, verify exit-0 rule | todo |
| `lobby-http` | HTTP + SSE server (axum or tiny_http), invite tokens, host token | todo |
| `lobby-brain` | planner / brain / auto loops, JSON extraction, agent-CLI calls | todo |
| `lobby-cli` | bin `lobby` (`up/join/work/task/note/status/…`) + worker | todo |

Parity rule (same as boat-studio-rust): Python output is the golden. `golden/tasks_vectors.json`
is captured from `lobby.py` by `golden/gen_tasks_vectors.py` (38 norm inputs, 841 overlap pairs,
22 junk paths, 9 cover cases, 9 conflict cases, 8 touch_base inputs). `cargo test` must reproduce
every value; new modules get their own vectors before the code.

Test spec: `attack_lock.py`'s 12 scenarios become Rust integration tests one-for-one (they start
their own bare origin + server checkout + state dir + free port, so the port must keep the same
CLI surface and HTTP routes).

Open decision: `plugin/desktop/plugin.js` (437 lines) is the Hermes Desktop dashboard. Under the
Rust-only rule it becomes server-rendered HTML/SSE from `lobby-http` (no JS logic), or an
egui/wasm view — decide before `lobby-http` lands.

## Template (Luda's repos)

Same shape as `hunterlaidlawwork/boat-studio-rust`: CI = `cargo fmt --check`,
`cargo clippy --locked --all-targets -- -D warnings`, `cargo test --workspace --locked`,
`sh -n install.sh`, CLI smoke; release on tag == Cargo version, per-OS build, `SHA256SUMS`,
`gh release upload`; `install.sh` builds with cargo or fetches the release binary and verifies
the sha256; `skills/lobby-rs/SKILL.md` in the repo and installed by install.sh into
`~/.agents/skills/`.
