#!/bin/bash
# Builds the Rattle core and holds it to the same golden vectors and differential
# sweep as the Rust twin: vectors/policy-v1.tsv, the twin binary, and the
# randomized sweep, all through the built binary. Needs RATTLE_HOME (see build.sh).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bash "$here/build.sh"
cargo build --locked --manifest-path "$here/twin/Cargo.toml" --bin lobby-policy-twin </dev/null
cd "$here/.."
export LOBBY_RATTLE_BIN="$here/build/lobby-policy-rattle"
export LOBBY_TWIN_BIN="$here/twin/target/debug/lobby-policy-twin"
export LOBBY_REQUIRE_RATTLE=1
cargo test --locked -p lobby-core --test rattle_vectors --test rattle_differential </dev/null
