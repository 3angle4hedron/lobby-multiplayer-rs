# lobby-multiplayer Rattle core

The pure task-rule and git-awareness decisions of `lobby-multiplayer` live here as a
Rattle core (`core/src/main.rt`, Rust dialect) with a Rust twin in
`../crates/lobby-core/src/tasks.rs` + `gitstate.rs` (wrapped by
`../crates/lobby-core/src/policy.rs`). Both speak the `TOUCH1` and `GIT1` wires and
must answer every line identically.

## Slice

Moved to Rattle: `norm_touch` (backslash fold, ASCII trim, posix normpath on the
literal part, wildcard tail), `posix_normpath`, `touch_base`, `fnmatch` (`*`, `?`,
`[seq]`, `[!seq]`, unterminated `[` as literal), `touches_overlap`, `is_junk`,
`touches_cover`, `task_conflicts`; and the git-awareness decisions: the local-first
sync plan (which upstream-changed paths are needed vs conflict with local edits) and
push-failure classification (`ok`, `non_fast_forward`, `rejected`, `auth`, `other`).

Stays in Rust: claims, the store, git worktrees, status parsing, the gate, HTTP and
CLI wiring. `lobby-core` calls the `tasks` and `gitstate` functions; the Rattle
binary is the parallel core and the differential oracle.

## Wire

One request line on stdin, one response line on stdout, exit 0 (errors are
`ERR <kind>` lines). Fields are tab-separated and ASCII-only. Lists are
comma-separated and must not contain commas themselves.

```text
TOUCH1<TAB>norm<TAB><path>                    -> <normalised touch>
TOUCH1<TAB>base<TAB><path>                    -> <literal prefix before * ? [>
TOUCH1<TAB>normpath<TAB><path>                -> <posix normpath>
TOUCH1<TAB>match<TAB><name><TAB><pattern>     -> <0|1>
TOUCH1<TAB>overlap<TAB><a><TAB><b>            -> <0|1>
TOUCH1<TAB>junk<TAB><path>                    -> <0|1>
TOUCH1<TAB>cover<TAB><touches csv><TAB><paths csv>   -> <uncovered paths csv>
TOUCH1<TAB>conflict<TAB><touches a csv><TAB><touches b csv> -> <0|1>
GIT1<TAB>syncplan<TAB><local dirty csv><TAB><upstream changed csv>
                                               -> <pull>|<needed csv>|<conflicts csv>
GIT1<TAB>pushkind<TAB><0|1><TAB><message>     -> ok|non_fast_forward|rejected|auth|other
```

Missing newline, trailing newline, a non-ASCII byte, an oversize input, an
unknown header/command and wrong arity each return their `ERR` line.

## Build and check

```bash
RATTLE_HOME=~/.local/share/rattle-toolchain/rattle-main/rattle bash rattle/check.sh
```

`build.sh` runs `rattle build --unproved` (no proof is checked; this carries no
theorem) and emits the static x86-64 Linux binary `rattle/build/lobby-policy-rattle`.
`check.sh` builds it and the twin binary, then runs:

- `crates/lobby-core/tests/rattle_vectors.rs`: the 162 pinned `TOUCH1` rows of
  `vectors/policy-v1.tsv` and the 25 `GIT1` rows of `vectors/git-v1.tsv` through the
  in-process twin, the twin binary and the Rattle binary, plus the oversize and
  non-ASCII cases. Rows include the `golden/tasks_vectors.json` expectations
  captured from Python `lobby.py` and hand-written framing-error rows.
- `crates/lobby-core/tests/rattle_differential.rs`: a deterministic 1200-case
  randomized sweep over all `TOUCH1` commands plus `GIT1 syncplan` and
  `GIT1 pushkind`; Rattle and the twin binary must return byte-identical responses.

`vectors/policy-v1.tsv` is written by
`cargo run --manifest-path rattle/twin/Cargo.toml --bin gen_vectors` (with
`LOBBY_RATTLE_BIN` pointing at the built core); the generator asserts every
hand-written expectation against the in-process twin, the twin binary and the
Rattle binary before it writes a row. `vectors/git-v1.tsv` pins the `GIT1` rows
generated from the same twin.

## Wiring

`crates/lobby-core/src/policy.rs` frames `tasks::*` over `TOUCH1` and
`gitstate::*` over `GIT1`; the twin crate `rattle/twin` re-exports it, so the twin
cannot drift from the Rust code the repo runs.
