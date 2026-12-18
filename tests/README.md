# Tests

Cargo keeps integration tests beside the crate they exercise, so the runnable tests live in:

- `crates/lobby-core/tests/tasks_golden.rs` — 6 golden-vector parity tests against
  `golden/tasks_vectors.json` (captured from the Python original).
- `crates/lobby-core` / `lobby-gate` / `lobby-http` / `lobby-cli` / `lobby-brain` — 3 unit tests.
- `crates/lobby-cli/tests/lobby_it.rs` — 9 end-to-end scenarios driving the real `lobby` binary
  over HTTP against throwaway bare origins, checkouts and state dirs. Shared harness:
  `crates/lobby-cli/tests/common/mod.rs`.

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
