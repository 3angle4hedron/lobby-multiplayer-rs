# Changelog

## Unreleased

- Hermes profile support: `--profile NAME` on `lobby work` routes the executor through
  `hermes -p NAME chat -q "<prompt>" -Q`; `--profile` on `lobby up` does the same for the planner
  and master brain (including `--auto`), and `lobby plan` / `lobby brain` / `POST /api/plan` /
  `POST /api/brain` accept a per-call `profile` override. `LOBBY_PROFILE` is the environment
  fallback everywhere; invalid profile names exit 2 (or return 400 on the API); the worker also
  exports `LOBBY_PROFILE` to the executor.
- Tests: 3 unit tests for profile resolution/argv and 2 integration scenarios with fake `hermes`
  shells covering the worker flag, env fallback, planner/brain routing, per-pass override and
  invalid-name refusal (23 tests total).
- Docs: "Part of the stack" section linking hermes-powerkit and littlebit-hermes-rs, plus
  `--profile` in README, MANUAL, API and OPERATIONS.

## 0.1.0 (18 Dec 2026)

First Rust rebuild of `lobby-multiplayer` (Python `lobby.py` @ `7189fbc`).

- `lobby-core`: the pure task rules (touch normalise, overlap, junk, cover, conflict) pinned by
  6 golden-vector tests; the SQLite board (same schema), atomic claims, lease reap, `claim_seq`
  fencing, snapshot; subprocess-with-timeout helper.
- `lobby-gate`: accept/verify gate in an isolated worktree, touches enforcement on branch and
  patch submissions, `--no-ff` merge to main and push, `verify_main`, agent worktrees.
- `lobby-brain`: planner (`plan`), master brain (`brain`), auto mode (`--auto`) with the
  evidence-gated `done`, `stalled` / `paused` states, resume; integrator and brain threads.
- `lobby-http`: all routes of the Python server — canvas page, `/api/state`, `/api/events` SSE,
  claim/submit/fail/heartbeat, task/plan/note/invite/brief/idea/brain/auto-resume, `/repo.bundle`,
  brief image upload (png/jpeg/gif/webp) and `/api/brief/<id>/raw`; serves the binary at `/lobby`.
- `lobby-cli`: one `lobby` binary with `up`, `join`, `work`, `task`, `plan`, `invite`, `brief`,
  `idea`, `brain`, `auto-resume`, `note`, `say`, `room`, `requeue`, `status`.
- 8 integration tests from the `attack_lock.py` scenarios: drain, touches bounce + requeue +
  gate-side patch enforcement, fencing across lease expiry, deps validation, host-writes-only +
  verify-only gate, planner through the validator, brain verdicts + auto done gate + resume,
  bundle fallback + patch submit.
- Parity audit fixes: chunked SSE flushed per chunk (tiny_http's buffered Response stalled the
  stream); empty base64 brief images rejected with the Python message; numeric-string ids
  accepted on claim/heartbeat/submit/fail/requeue/deps/priority and brain idea ids; `PLAN_LOCK`
  held through `apply_plan`; heartbeat bot id trimmed; `room --last 0` matches Python; worker
  heartbeat keeper stops on every failure path.
- 9 integration tests now: the 8 above plus HTTP parity edges (image validation/snapshot,
  ` host` refusal, numeric-string ids, `room --last 0`, chunked SSE initial comment).
- Repository layout: `ARCHITECTURE.md`, `CONTRIBUTING.md`, `docs/` (API, parity, operations),
  `tests/README.md`, categorized skill at `skills/productivity/lobby-multiplayer-rs/SKILL.md`,
  `install.ps1`, CI running fmt/clippy/tests/rustdoc/release build/shell syntax/demo, release
  workflow tag-gated to the Cargo version with `SHA256SUMS.txt`, weekly `cargo audit` workflow.
- Repo carries Rust source only; golden vectors are frozen JSON fixtures, the reference Python generator is archived outside the repo.
- Repository presentation: README in the product style (badges, hero image, real screenshots from
  `examples/demo.sh`, `cargo test` and a live page), `docs/MANUAL.md`, `RELEASE_NOTES.md`,
  issue/PR templates, weekly Dependabot for cargo and GitHub Actions, `deny.toml` with a
  `cargo-deny` CI job.
