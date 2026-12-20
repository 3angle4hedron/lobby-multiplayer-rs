# Operations

## Install

```sh
./install.sh
```

Uses `PREFIX` (default `$HOME/.local`) for `bin/lobby`, and installs the agent skill into
`$HOME/.agents/skills/productivity/lobby-multiplayer-rs/` (override with `SKILLS_DIR`). With
`cargo` on the PATH it builds this checkout (`cargo build --release --locked --bin lobby`);
otherwise (or if the build fails) it downloads
`lobby-v<version>-x86_64-linux` and `SHA256SUMS.txt` from the GitHub release, verifies the
checksum with `sha256sum -c`, and installs it. Only Linux x86_64 has a prebuilt asset today.

On Windows, `install.ps1` builds from source with `cargo` and copies `lobby.exe` plus the skill.
No Windows prebuilt is published yet, so `cargo` is required.

## Host a lobby

```sh
lobby up --repo /path/to/clean/checkout \
  --goal "what we are building" \
  --verify "make test" \
  --host 0.0.0.0 --port 8787
```

- The checkout must be clean and have a pushable `origin` (or pass `--repo-url`).
- `--verify` is re-run on every candidate branch before merge and should pass on the seed.
- `--profile NAME` (or `LOBBY_PROFILE`) runs the planner and master brain through that Hermes
  profile (`hermes -p NAME chat -q ...`), e.g. a `researcher` profile on the host.
- State lives under `--state` (default `$LOBBY_HOME/server`, `$LOBBY_HOME` default `~/.lobby`).
  It contains `lobby.db` and `host.token`; both are 0600 and the directory is 0700. Back it up
  as a directory; do not share `host.token`.
- On a public link (tunnel, Tailscale), pass `--host-writes-only`: it implies
  `--gate-verify-only` so member-authored `accept` commands never run on the host. Both require
  `--verify`.

## Join and work

The page at `/` or an invite link `/i/<code>` gives a one-line command:

```sh
curl -fsSL http://HOST:8787/lobby -o lobby && chmod +x lobby && \
  ./lobby work --lobby http://HOST:8787 --token=TOKEN --bot zoe-1
```

The worker clones the repo published in the lobby state; if that clone or `ls-remote` fails it
falls back to `GET /repo.bundle` and submits a git patch instead of pushing a branch. A worker
exits code 3 after `--lost-after` consecutive failed claims (default 5); `--once` claims at most
one task. Add `--profile NAME` (or `LOBBY_PROFILE`) to run that worker as one hermes-powerkit
profile, for example `--profile repo-engineer`; Hermes is called as
`hermes -p NAME chat -q "<prompt>" -Q`.

## Public link checklist

- `--host-writes-only` on; `--verify` set; ensure `--verify` passes on the seed.
- The host code in `<state>/host.token` is the only credential for brief/invite/plan/brain under
  that flag; hand it out only to the host operator.
- Anyone who can reach the lobby can read `/api/state`, `/lobby` and `/repo.bundle` by design.
- Do not run with `--gate-verify-only` off for invitees you do not trust: task `accept` strings
  execute as shell on the host in the default mode.

## Recovery

- A task blocked after repeated failures is put back with `lobby requeue --task N` (by any
  member token), which resets `attempts` and bumps the fence.
- Auto mode in `done` / `stalled` / `paused` is resumed with `lobby auto-resume` (or
  `POST /api/auto/resume`), which keeps `rounds_used` cumulative and buys
  `--auto-resume-rounds` passes.
- A stale lease returns the task to the pool on the next claim/snapshot (`task.reaped` event);
  it spends an attempt.
- Inspect the board with `lobby status --lobby URL` or `GET /api/state`. The DB is plain SQLite
  and readable by either the Rust binary or the reference Python client.
- A task bounced with `merge failed (conflict in <paths>)` or `origin/main moved and conflicted
  with the gate merge (conflict in <paths>)` leaves the host checkout at `origin/main` and clean;
  `lobby requeue --task N` and a worker retry start on the new main. A member clone that is
  behind, has local edits, or has conflicts: `lobby git status --repo DIR [--json]` then
  `lobby git sync --repo DIR [--json]` (local-first; conflicting paths are named, local copies
  stay in the stash).
