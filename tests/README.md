# Tests

Cargo keeps integration tests beside the crate they exercise, so the runnable tests live in:

- `crates/lobby-core/tests/tasks_golden.rs` — 6 golden-vector parity tests against
  `golden/tasks_vectors.json` (captured from the Python original).
- `crates/lobby-core` / `lobby-gate` / `lobby-http` / `lobby-cli` / `lobby-brain` — 34 unit
  tests (20 in `lobby-core`: task rules, profile resolution, the `TOUCH1`/`GIT1` wire and
  `gitstate` parsing/local-first sync/push decisions; 14 in `lobby-cli`: `group ask` scoring,
  user-scaled selection and effort, ASK parsing, verdict parsing, brief cap, fast mode,
  discovery, receipts, and the `git` CLI parse).
- `crates/lobby-core/tests/rattle_vectors.rs` + `rattle_differential.rs` — 3 Rattle core tests:
  187 pinned vectors (162 `TOUCH1` + 25 `GIT1`) through the twin, the twin binary and the Rattle
  binary, plus a 1200-case differential sweep.
- `crates/lobby-cli/tests/lobby_it.rs` — 22 end-to-end scenarios driving the real `lobby` binary
  over HTTP against throwaway bare origins, checkouts and state dirs, including 4 git-awareness
  scenarios (`lobby git status|sync` local-first/conflict/rebase, `/api/git` + page chip, gate
  conflict on a moved origin and requeued retry). Shared harness:
  `crates/lobby-cli/tests/common/mod.rs`.
- `crates/lobby-cli/tests/group_it.rs` — 8 `lobby group ask` scenarios driving the real binary
  against a throwaway `~/.hermes` and a fake `hermes` shell script: relevance selection,
  parallel calls, ASK routing and hop cap, unknown/repeated targets, chair/`--no-chair`,
  receipts, `--dry-run` making no calls, until-done verdict/gaps/NEXT loop with round-2 peer
  ASK, cap stop reasons (max_rounds/budget/timeout), `--fast`, and the 1-round vs until-done
  benchmark.

Run everything from the repo root:

```sh
cargo test --workspace
```

The no-model demo (`examples/demo.sh`) is the fastest single end-to-end check:

```sh
cargo build --release --locked
LOBBY_BIN=target/release/lobby sh examples/demo.sh
```

Fixtures use `std::env::temp_dir()` and ephemeral ports; no test depends on a developer's home
directory or a running service.
