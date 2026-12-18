# Changelog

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
