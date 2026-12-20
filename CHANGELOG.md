# Changelog

## Unreleased

- **Git awareness for the live shared repo.** New `lobby git status --repo DIR [--json]`
  (branch, HEAD, upstream, ahead/behind, changed paths with staged/unstaged/untracked/conflict
  flags, unmerged paths, in-progress operation) and `lobby git sync --repo DIR [--remote origin]
  [--branch B] [--json]` — a local-first pull: fetch, keep local edits, stash only the paths
  upstream also changed, fast-forward or rebase local commits, merge the stash back, name
  conflicting paths and keep the local copy in the stash (exit 0 synced/up to date, 1
  blocked/conflict, 2 bad repo or fetch). `lobby up` prints the checkout's git state and warns
  when behind; `GET /api/git` (member token) serves the live state and the page header shows a
  git chip. Worker: a non-fast-forward branch push fetches, rebases once on the new `main` and
  retries, naming conflicting paths on a rebase conflict. Gate: merge/am failures name the
  conflicting paths; when `origin/main` moved while the gate worked it fetches and merges
  origin/main, retries the push once, and on conflict resets local `main` to `origin/main` and
  bounces the task so the retry starts clean. Pure decisions (`sync_plan`, `classify_push`) live
  in `lobby-core::gitstate` and in the Rattle core over a new `GIT1` wire (25 pinned vectors in
  `rattle/vectors/git-v1.tsv`, differential sweep extended). Tests: 6 `gitstate` unit tests, 1
  CLI parse test, 4 integration scenarios (CLI status/sync local-first + conflict markers,
  rebase + untracked conflict, `/api/git` auth + live dirty state + page chip, gate conflict on
  moved origin + requeued retry) — 73 tests total.

- **Rattle core for the pure task rules.** `rattle/core/src/main.rt` ports `norm_touch`,
  `posix_normpath`, `touch_base`, `fnmatch`, `touches_overlap`, `is_junk`, `touches_cover`
  and `task_conflicts` to the Rattle Rust dialect over a `TOUCH1` wire; the Rust twin is
  `lobby-core`'s `tasks` + `policy` module, exposed by the `rattle/twin` binary. 162 pinned
  vectors (`rattle/vectors/policy-v1.tsv`, including the Python `lobby.py` golden cases) and a
  1200-case differential sweep agree across in-process twin, twin binary and Rattle binary.
  `bash rattle/check.sh` builds and checks it.

- **Planner, master brain and auto mode are ON by default and toggleable at runtime.**
  `Config.planner_enabled` / `brain_enabled` default true and `auto_mode` now defaults true;
  `lobby up --no-planner | --no-brain | --no-auto` start disabled (`--brain` / `--auto` keep
  parsing as legacy no-ops). `GET /api/toggles` → `{planner, brain, auto_mode, defaults}`,
  `POST /api/toggles` (host token, booleans validated, 400 on unknown/non-boolean) persists the
  per-lobby choice in meta so restarts keep it and applies it immediately. `GET /api/state`
  carries `toggles`; the lobby page has Planner / Master brain / Auto mode checkboxes; CLI
  `lobby toggles` and `lobby toggle planner|brain|auto on|off`; `lobby status` prints the state.
  While the brain is off `brain_tick`/`run_brain` skip silently (no agent call, no error event);
  planner off makes `/api/plan` 409; auto off stops auto rounds and `/api/auto/resume` 409;
  toggling brain/auto back on wakes the loop without a restart. A `done` verdict is refused when
  no `--verify` is configured. Tests: config defaults, auth/validation/persistence/immediate
  effect (brain disabled → tick no-op, auto off → no auto round), CLI parse, page content.
- `lobby group ask` councils now run **until done** and stay token-budgeted:
  `--until-done` / `--done "<criteria>"` loops rounds (default `--max-rounds 4`); the chair ends
  each round with `VERDICT: DONE|CONTINUE`, `GAPS:` and `NEXT:`; on CONTINUE only the NEXT-named
  profiles (or gap-relevant fallback) run at escalated effort with the capped digest and gaps —
  never full transcripts. Low/medium effort prompts ask for concise gists, low/medium answers
  reach the chair as capped digests (320/1200 chars, 12,000 total), zero-relevance profiles are
  skipped, and the profile index is built once per run. Caps: `--budget-tokens` (estimated
  tokens = chars/4 across prompts+answers), `--digest-chars` (1200), `--max-seconds` (600),
  `--fast` (K ≤ 3, effort ≤ medium, 1 round unless `--until-done`). Stop reasons recorded:
  `done|max_rounds|budget|timeout|no_answer`. Receipts add `rounds[]`
  (selected[{profile, effort, ok, ms, est_tokens_in, est_tokens_out}], peer_asks[], chair{ok,
  verdict, gaps, next, stopped_reason}, totals{ms, est_tokens}), overall `totals`, `metrics`,
  `savings`, `stopped_reason` and `final_answer`; `--json` includes metrics/savings and the
  human output prints `group metrics:` + `savings:`. Peer `ASK` routing works in every round.
- Tests: 8 group integration scenarios (3 new: until-done loop/verdict/round-2 peer ask, cap stop
  reasons max_rounds/budget/timeout + `--fast`, and the fake-hermes benchmark 1-round vs
  until-done) and 10 group unit tests (verdict parsing, brief cap, fast/relevance plan) — 41
  tests total. Measured fake-hermes benchmark: 1-round 540 ms / 628 est tokens vs until-done
  2 rounds 809 ms / 1430 est tokens (single round skips a round when the chair is already done).
- Docs: until-done, fast, brief/digest and receipt/JSON metrics in README, MANUAL, API reference,
  changelog and the repo skill.
- Hermes profile support: `--profile NAME` on `lobby work` routes the executor through
  `hermes -p NAME chat -q "<prompt>" -Q`; `--profile` on `lobby up` does the same for the planner
  and master brain (including `--auto`), and `lobby plan` / `lobby brain` / `POST /api/plan` /
  `POST /api/brain` accept a per-call `profile` override. `LOBBY_PROFILE` is the environment
  fallback everywhere; invalid profile names exit 2 (or return 400 on the API); the worker also
  exports `LOBBY_PROFILE` to the executor.
- Tests: 3 unit tests for profile resolution/argv and 2 integration scenarios with fake `hermes`
  shells covering the worker flag, env fallback, planner/brain routing, per-pass override and
  invalid-name refusal (23 tests total at that point; 34 after group ask).
- Docs: "Part of the stack" section linking hermes-powerkit and littlebit-hermes-rs, plus
  `--profile` in README, MANUAL, API and OPERATIONS.
- `lobby group ask`: standalone group query over Hermes profiles. Discovers profiles under
  `~/.hermes/profiles` (plus the `default` profile at `~/.hermes`) without an LLM: role
  title/text/bullets from `SOUL.md` and skill names/descriptions from `SKILL.md` files up to
  depth 6, skipping hidden folders; scores by keyword overlap with the question. Selection count
  scales with `--users` (`K = clamp(2 + floor(log2(users)) [+1 strong top], 2, min(total, users+2,
  --max-profiles))`; `--profiles all` with users >= total selects all; explicit lists pick
  exactly the named profiles). Effort: top scorer high, next two medium, rest low, capped by
  global auto effort (users 1 low / 2-3 medium / 4+ high, +1 for complex questions) or
  `--effort`. Selected profiles run in parallel via `hermes -p NAME chat -q <prompt> -Q` with a
  `GROUP EFFORT:` header, roster and `ASK <profile>: <question>` rule. Final ASK lines route a
  high-effort peer call (known, not self, not already asked; unknown/repeated targets recorded
  as errors; max 2 hops / 2 peer asks per answer). The `default` master brain chairs a synthesis
  (`CHAIR default`) unless `--no-chair` (deterministic `NO-CHAIR` merged report, no consensus
  claim). Every real run writes a new receipt under
  `~/.local/share/lobby/group-receipts/<UTC-ts>-<nonce>.json` (never overwritten); `--dry-run`
  calls nothing; `--json` prints the result. `--hermes PATH` and `--timeout SECS` tune calls.
- Tests: 7 unit tests for group tokenising/scoring, user-scaled selection and effort, ASK line
  parsing, role/skill discovery (depth 6, hidden dirs skipped), read-only parsing and receipt
  non-overwrite; 4 integration scenarios against a fake `hermes` script covering parallel
  selection, ASK routing, hop cap, unknown/repeated target errors, chair/`--no-chair`, receipts
  and `--dry-run` making no calls (34 tests total).
- Docs: `group ask` in README, MANUAL, API reference, changelog and the repo skill.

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
