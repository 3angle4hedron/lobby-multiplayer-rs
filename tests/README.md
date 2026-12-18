# Tests

Cargo keeps integration tests beside the crate they exercise, so the runnable tests live in:

- `crates/lobby-core/tests/tasks_golden.rs` — 6 golden-vector parity tests against
  `golden/tasks_vectors.json` (captured from the Python original).
- `crates/lobby-core` / `lobby-gate` / `lobby-http` / `lobby-cli` / `lobby-brain` — 13 unit tests
  (6 in `lobby-core` for task rules and profile resolution, 7 in `lobby-cli` for `group ask`
  scoring, user-scaled selection and effort, ASK parsing, discovery and receipts).
- `crates/lobby-cli/tests/lobby_it.rs` — 11 end-to-end scenarios driving the real `lobby` binary
  over HTTP against throwaway bare origins, checkouts and state dirs. Shared harness:
  `crates/lobby-cli/tests/common/mod.rs`.
- `crates/lobby-cli/tests/group_it.rs` — 4 `lobby group ask` scenarios driving the real binary
  against a throwaway `~/.hermes` and a fake `hermes` shell script: relevance selection,
  parallel calls, ASK routing and hop cap, unknown/repeated targets, chair/`--no-chair`,
  receipts, and `--dry-run` making no calls.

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
