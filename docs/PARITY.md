# Parity with the Python original

Source of truth: `~/projects/lobby-multiplayer` @ `7189fbc`
(`skills/lobby-multiplayer/scripts/lobby.py`, 133,917 B, stdlib-only Python 3). The Python repo
is not modified by this workspace and is not a runtime dependency.

## What the Python is

| file | lines | what |
|---|---:|---|
| `skills/lobby-multiplayer/scripts/lobby.py` | 2,677 | HTTP server + SSE, SQLite board, claims/leases, integrator gate, planner/brain/auto, worker, CLI |
| `skills/lobby-multiplayer/scripts/attack_lock.py` | 1,246 | 12-scenario adversarial suite — the behavioural spec |
| `plugin/` | — | Hermes desktop plugin; not part of the Rust product |
| `examples/demo.py` | 241 | Python demo; replaced by `examples/demo.sh` |

`lobby.py` section map: task rules 181–262 · events/SSE 270–325 · server core 326–525
(`claim_task`, `gate_check`, `integrate`, `integrator_loop`) · planner 526–738 · invites/brief/
brain 739–1096 · HTTP server 1097–1852 · CLI client 1853–2210 · worker 2210–2525 ·
argparse/main 2526–2677.

## Rust implementation map

| crate | holds |
|---|---|
| `lobby-core` | task rules (touch normalise/overlap/junk/cover/conflict), git state parser + local-first sync/push decisions (`gitstate`), board + claims (SQLite via `rusqlite`), lease/reap, snapshots, `App` shared state, subprocess-with-timeout |
| `lobby-gate` | git integration: worktree, `gate_check`, `integrate` (branch + patch), conflict naming, origin-moved push retry/reset, `status_of`/`status_json`, touches enforcement, junk filtering, verify exit-0 rule, `verify_main`, agent worktrees |
| `lobby-http` | HTTP + SSE server (tiny_http), all routes, invite tokens, host token, brief images, `/lobby` binary, `/repo.bundle`, page |
| `lobby-brain` | planner / brain / auto loops, JSON extraction, agent-CLI calls, integrator + brain threads |
| `lobby-cli` | bin `lobby` (`up/join/work/task/plan/invite/brief/idea/brain/auto-resume/note/say/room/requeue/status` + Rust extension `git status|sync`) + worker, integration suite |

## CLI parity

Every Python subcommand is present with the same flags and defaults: `up` (all 26 flags
including `--repo-url`, `--advertise`, `--gate-verify-only`, `--host-writes-only`,
`--planner-*`, `--brain-*`, `--auto-*`), `join`, `task`, `plan`, `invite`, `brief`, `idea`,
`auto-resume`, `brain`, `note`, `say`, `room`, `requeue`, `status`, `work`. Output formats follow
`cmd_*`. `work` has the same `--name`, `--repo-url`, `--dir`, `--poll`, `--lost-after`, `--once`,
`--max-tasks`, `--timeout`, `--hermes-bin`, `--hermes-args`, `--exec`, `--no-local-check` options.

## HTTP parity

Routes match `make_handler` except the deliberate binary swap below:

- GET: `/`, `/index.html`, `/i/<code>`, `/api/brief/<id>/raw`, `/repo.bundle`, `/api/state`,
  `/api/events`, `/api/claim`, `/lobby` (replaces `/lobby.py`).
- POST: `/api/join`, `/api/bot`, `/api/heartbeat`, `/api/claim/heartbeat`, `/api/submit`,
  `/api/fail`, `/api/requeue`, `/api/task`, `/api/plan`, `/api/note`, `/api/invite`,
  `/api/invite/redeem`, `/api/brief`, `/api/idea`, `/api/brain`, `/api/auto/resume`.
- Same status codes and error strings on the paths the Python handler returns (401/400/403/
  404/409/413/500/502/204), same 12 MB body cap, 4 MB decoded image cap, PNG/JPEG/GIF/WebP
  accept-list with SVG refused, and `/raw` responses with `nosniff` + `Content-Security-Policy:
  sandbox`.
- Host token auth (`X-Lobby-Token` or `?token=`) and role checks for host-writes-only on brief,
  invite, plan, brain and auto/resume.

## Deliberate differences

1. `GET /lobby` serves the host's current `lobby` binary; the Python `GET /lobby.py` served the
   Python script. `lobby join` and the page print `curl … /lobby -o lobby && chmod +x lobby &&
   ./lobby work …`. The old `/lobby.py` path is not served (the Python script cannot drive the
   Rust binary).
2. The worker writes its running binary to `<worker>/lobby` and the task prompt's room-chat
   helpers call it instead of `python3 lobby.py`.
3. The desktop plugin is not ported; the server page covers the same join/invite/brief/idea/
   board/auto UI.
4. Git awareness is a Rust extension, not in the Python original: `lobby git status|sync`
   (local-first pull with conflict naming), `GET /api/git` (member token), the page git chip,
   the `lobby up` git line, a worker rebase-on-moved-main retry, and gate conflict naming with
   origin-moved retry/reset. The pure decisions live in `lobby-core::gitstate` and the Rattle
   core (`GIT1` wire, `rattle/vectors/git-v1.tsv`); the task rules and all Python-parity
   paths are unchanged.

## Golden vectors

`golden/tasks_vectors.json` is captured from Python `lobby.py` (38 norm inputs, 841 overlap pairs,
22 junk paths, 9 cover cases, 9 conflict cases, 8 touch_base inputs). `cargo test` reproduces
every value in `lobby-core/tests/tasks_golden.rs`. The vectors are frozen JSON fixtures; the
reference Python generator is archived outside the repo. The repo is 100% Rust source.

## Integration scenarios

`crates/lobby-cli/tests/lobby_it.rs` ports the adversarial behaviours from `attack_lock.py`:
drain happy path, touches bounce + block + requeue + gate-side patch enforcement, fencing
(`claim_seq` across lease expiry), deps validation, roles (`--host-writes-only` +
`--gate-verify-only`), plan through the validator, brain verdicts + auto `done` gate + resume,
bundle fallback + patch submit, and HTTP parity edges (empty image rejection, image snapshot,
` host` trim, numeric-string ids, `room --last 0`, SSE chunked flush). Each starts its own bare
origin + checkout + state dir + free port and drives the real binary.

## Gaps found in this audit and fixed in Rust

- **SSE did not flush.** `tiny_http::Response` streamed through a 1 KB `BufWriter` with no
  flush until EOF; the initial `: lobby` comment and events sat in the buffer (test read empty
  for 5s). Fixed by taking the raw writer and flushing each chunked frame like Python `_sse`.
- **Empty brief image accepted.** `data:image/png;base64,` inserted a 0-byte image; Python's
  regex requires `(.+)`. Now returns 400 with the same message.
- **Numeric-string body ids.** Python casts `int()` on `claim`, `task`, `priority` and
  `idea.id`; Rust accepted JSON numbers only. Added the same number-or-digit-string parsing for
  `/api/claim/heartbeat`, `/api/submit`, `/api/fail`, `/api/requeue`, `/api/task` deps/priority
  and brain idea ids.
- **`/api/plan` released its lock before `apply_plan`.** Python holds `PLAN_LOCK` across
  planner + apply; Rust now drops it after apply.
- **Heartbeat bot id was not trimmed** on `/api/heartbeat` (Python strips it); fixed, and pinned
  by the ` host` note test.
- **Room `--last 0`** printed nothing instead of every note because Python's `notes[-0:]`
  returns all; matched the Python slice behaviour.
- **Worker keeper thread** now gets its stop flag on every failure path (Python `fail()` sets
  `stop` before posting), so a failed task stops heartbeating immediately.

## Test command

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items
```
