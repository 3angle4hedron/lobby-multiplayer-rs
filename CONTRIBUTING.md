# Contributing

This repo is the Rust rebuild of `lobby-multiplayer`. The Python original
(`~/projects/lobby-multiplayer`) is the parity specification; do not modify it and do not add
Python, Node, Go or shell implementations of product logic. New logic is Rust; shell is glue
(the installer and the demo).

## Prerequisites

- Rust stable (`rustup`), with `clippy` and `rustfmt` components.
- `git` on the path (the harness shells out to it).
- Linux or macOS for the full test suite (`examples/demo.sh` uses POSIX `sh` tools). Windows is
  buildable in principle through `install.ps1` but the integration suite has not been run there.

## Local gates

Run these before every commit; CI runs the same checks:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items
cargo deny check          # deny.toml; needs cargo-deny installed
cargo build --release --locked
LOBBY_BIN=target/release/lobby sh examples/demo.sh
PREFIX=/tmp/lobby-prefix sh install.sh
sh -n install.sh
```

The suite has 18 tests: 6 golden-vector parity tests (task rules against vectors captured from
the Python original), 3 unit tests and 9 integration scenarios that each start a real `lobby up`
against a throwaway bare origin + checkout and drive the HTTP API/worker/gate.

## Parity rules

- `golden/tasks_vectors.json` is captured from the Python `lobby.py`; it is the source of truth
  for `norm_touch`, `touches_overlap`, `touches_cover`, `task_conflicts`, `is_junk` and
  `touch_base`. The vectors are frozen JSON fixtures; the reference Python generator is archived
  outside the repo. Do not edit the vectors by hand.
- Keep the SQLite schema compatible with the Python original so either binary can open a state
  DB. Migrations for older DBs belong in `cmd_up`/store startup.
- State rules that have bitten the port and are pinned by tests: never call `auto_status` while
  holding the store lock; `row_dict` must be idempotent; `claim_seq` is bumped on claim and on
  requeue; touched-path checks run at the worker commit and again in the gate for both branch
  and patch submissions; SSE flushes every chunk.
- Public-link safety: `--host-writes-only` implies `--gate-verify-only`; both refuse to start
  without `--verify`. Do not weaken those checks.

## Making a change

1. Read [ARCHITECTURE.md](ARCHITECTURE.md) and the relevant crate module docs.
2. Add or update a test with the fix. Integration tests live in
   `crates/lobby-cli/tests/lobby_it.rs`; the shared harness is `tests/common/mod.rs`.
   Fixtures must write under `std::env::temp_dir()` and bind free ephemeral ports.
3. Keep the CLI/HTTP output compatible unless a deliberate difference is documented in
   [docs/PARITY.md](docs/PARITY.md).
4. Quote measured command output in the PR/commit message, never predicted numbers.
5. Never delete files; archive pruned material under `attic/`.

## Commit and PR style

- One focused change per commit. Conventional prefix (`fix:`, `feat:`, `docs:`, `ci:`) or the
  repo's short `lobby-rs:` style is fine; explain what changed and what was run.
- CI (`.github/workflows/ci.yml`) must be green: format, clippy `-D warnings`, tests, rustdoc
  with `-D warnings`, release build, `sh -n`, and the demo. The audit workflow runs `cargo audit`
  weekly and on lockfile changes.
- Release tags are `v<Cargo.toml version>`; `.github/workflows/release.yml` refuses a tag that
  disagrees with `[workspace.package] version`, builds on Ubuntu 22.04, and publishes
  `lobby-v<version>-x86_64-linux` plus `SHA256SUMS.txt`.


## Community contribution path — built by community, for community

**Built by community, for community.** Anyone can push a change: you do not need write access to
the repo. The path is always **fork → branch → pull request**.

```sh
# 1. fork on GitHub, clone your fork
git clone git@github.com:<you>/lobby-multiplayer-rs.git && cd lobby-multiplayer-rs
git remote add upstream https://github.com/Lobotomy-Labs/lobby-multiplayer-rs.git
# 2. short-lived branch off main
git switch -c feat/my-change
# 3. commit with a DCO sign-off and a Conventional Commit subject
git commit -s -m "feat(scope): imperative summary"
# 4. push to your fork and open the PR
git push -u origin feat/my-change
gh pr create --repo Lobotomy-Labs/lobby-multiplayer-rs --base main --fill
```

- **Branches:** `feat/<slug>`, `fix/<slug>`, `docs/<slug>`, `chore/<slug>`, `refactor/<slug>`,
  `test/<slug>`, `perf/<slug>`, `ci/<slug>`, `build/<slug>`. `main` is the only long-lived branch.
- **Commits:** Conventional Commits (`<type>(<scope>): <imperative summary>`) and a DCO sign-off
  (`git commit -s`, [developercertificate.org](https://developercertificate.org/)). No CLA form.
- **Gates:** the repo's `.github/workflows/ci.yml` is the source of truth; run it locally before
  pushing — `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`,
  `cargo test --locked`, `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`, plus `sh -n`
  on install scripts. A PR merges only with CI green.
- **Licence:** MIT OR Apache-2.0; contributions are accepted under the same dual licence.
- **Labels:** `good first issue` marks scoped starter work (file pointer + expected test);
  `build-request` feeds the community loop. See [docs/LABELS.md](docs/LABELS.md).
- **Community loop:** issues, feature requests and build requests go through
  `community-build scan` → `plan` (master brain) → `build` (branch, gates, PR) → `release`
  (next tagged version); see
  [community-build-rs](https://github.com/Lobotomy-Labs/community-build-rs) and the
  *Community loop* section of
  [HOW-IT-WORKS.md](https://github.com/Lobotomy-Labs/lobotomy-stack/blob/main/HOW-IT-WORKS.md).
- **After merge:** a release is tagged `vX.Y.Z` (matching `Cargo.toml`), the release workflow
  builds artifacts + `SHA256SUMS` and publishes the GitHub release automatically.
- **Conduct:** [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). **Security:** report privately, see
  [SECURITY.md](SECURITY.md).
