# CLI and HTTP reference

## CLI

```
lobby up            --repo DIR [--repo-url URL] [--goal TEXT] [--verify CMD]
                    [--gate-verify-only] [--verify-timeout 300] [--name lobby]
                    [--host 127.0.0.1] [--advertise URL] [--port 8787]
                    [--lease 600] [--max-attempts 3] [--state DIR]
                    [--host-writes-only]
                    [--planner-bin hermes] [--planner-cmd CMD] [--plan-timeout 600]
                    [--brain] [--brain-cmd CMD] [--brain-bin hermes]
                    [--profile NAME] [--brain-interval 20] [--auto]
                    [--no-planner] [--no-brain] [--no-auto]
                    [--auto-resume-rounds 1] [--auto-rounds 8]
lobby join          --lobby URL --name NAME
lobby task          --lobby URL --token T --title T [--spec TEXT|-] [--spec-file FILE]
                    [--touches a,b] [--accept CMD] [--deps 1,2] [--priority N]
lobby plan          --lobby URL --token T [--goal TEXT] [--profile NAME]
lobby invite        --lobby URL --token T [--note TEXT]
lobby brief         --lobby URL --token T [--text TEXT|-] [--link] [--image FILE]
lobby idea          --lobby URL --token T [--text TEXT|-]
lobby brain         --lobby URL --token T [--profile NAME]
lobby auto-resume   --lobby URL --token T
lobby note          --lobby URL --token T --text TEXT
lobby say           --lobby URL --token T --text TEXT|- [--bot NAME]
lobby room          --lobby URL [--last 20]
lobby requeue       --lobby URL --token T --task N
lobby status        --lobby URL
lobby toggles       --lobby URL
lobby toggle        planner|brain|auto on|off --lobby URL --token T
lobby work          --lobby URL --token T --bot NAME [--name NAME]
                    [--repo-url URL] [--dir DIR] [--poll 2.0] [--lost-after 5]
                    [--once] [--max-tasks 0] [--timeout 900]
                    [--hermes-bin hermes] [--hermes-args ARGS] [--profile NAME]
                    [--exec CMD] [--no-local-check]
lobby group ask     --question TEXT [--profiles all|a,b,c] [--users 1]
                    [--max-profiles 0] [--effort auto|low|medium|high]
                    [--until-done] [--done CRITERIA] [--max-rounds 4]
                    [--budget-tokens 0] [--digest-chars 1200] [--fast]
                    [--max-seconds 600] [--hermes hermes] [--timeout 300]
                    [--json] [--dry-run] [--no-chair]
lobby git status    --repo DIR [--json]
lobby git sync      --repo DIR [--remote origin] [--branch B] [--json]
```

`lobby git status` reports the shared checkout's git state: branch, HEAD, upstream, ahead/behind,
changed paths (staged/unstaged/untracked/conflict), unmerged paths and an in-progress operation
(`merge`, `rebase`, `cherry-pick`, `revert`, `bisect`). `lobby git sync` is a local-first pull of
the shared branch: it fetches `--remote`/`--branch`, keeps local edits, stashes only the paths
upstream also changed, fast-forwards (or rebases when there are local commits), merges the stashed
edits back, and names conflicting paths. Exit codes: 0 synced/up to date, 1 blocked/conflict, 2
bad repo or fetch failure. `--json` prints the structured result
(`ok`, `action`: `up_to_date|fast_forward|rebase|blocked`, `ahead`, `behind`, `needed`,
`conflicts`, `stashed`, `conflict_paths`, `message`).

`--profile NAME` routes Hermes calls through `hermes -p NAME chat -q "<prompt>" -Q`; the
`LOBBY_PROFILE` environment variable is the fallback. On `up` it applies to the planner and the
master brain; on `work` it applies to that worker's executor; on `plan` and `brain` it overrides
the profile for that one request. Invalid names exit 2 on the CLI and return 400 on
`/api/plan` / `/api/brain`.

`lobby group ask --question TEXT [--profiles all|a,b,c] [--users 1] [--max-profiles 0]
[--effort auto|low|medium|high] [--until-done] [--done CRITERIA] [--max-rounds 4]
[--budget-tokens 0] [--digest-chars 1200] [--fast] [--max-seconds 600] [--hermes hermes]
[--timeout 300] [--json] [--dry-run] [--no-chair]` is a standalone group query: it indexes
`~/.hermes/profiles/*` and the `default` profile at `~/.hermes` once per run (role from `SOUL.md`,
skills from `SKILL.md` at depth ≤6), skips zero-relevance profiles, selects by keyword relevance
scaled by `--users`, assigns low/medium/high effort, calls them in parallel with
`hermes -p NAME chat -q ... -Q` using a compact shared brief (goal, acceptance criteria, capped
digest, peers), routes final `ASK <profile>: <question>` lines for up to 2 hops / 2 peer asks per
answer, and chairs each round with `default` unless `--no-chair`. With `--until-done` (or
`--done CRITERIA`) the chair returns `VERDICT/GAPS/NEXT`; CONTINUE runs only the NEXT/gap profiles
at escalated effort with digest+gaps until DONE or caps (`--max-rounds`, `--budget-tokens` =
chars/4, `--max-seconds`) hit (`stopped_reason`: done|max_rounds|budget|timeout|no_answer).
Receipts under `~/.local/share/lobby/group-receipts/` carry `rounds[]`, `totals`,
`metrics`/`savings`, `stopped_reason` and `final_answer`; `--json` includes metrics.

Environment: `LOBBY_HOME` (default `~/.lobby`) holds the default server state dir
(`$LOBBY_HOME/server`) and worker checkouts (`$LOBBY_HOME/work/<slug>`). `LOBBY_PROFILE` is the
fallback Hermes profile. Git subprocesses run with `GIT_TERMINAL_PROMPT=0` and
`GIT_ASKPASS=/bin/true`.

## HTTP API

Auth token is `X-Lobby-Token: <token>` or `?token=<token>`. The host token
(`<state>/host.token`) resolves to role `host`; member tokens resolve to role `member`. JSON
bodies are capped at 12 MB (over → 413). Missing/invalid JSON is treated as `{}` like the Python
handler.

### GET

| path | result |
|---|---|
| `/`, `/index.html`, `/i/<code>` | The lobby page (same HTML; the invite path pre-fills the code) |
| `/lobby` | The host's `lobby` binary (`application/octet-stream`) |
| `/api/brief/<id>/raw` | Brief image bytes; `nosniff`, `CSP: sandbox`, `Cache-Control: max-age=60`; 404 on bad id / no image / missing file |
| `/repo.bundle` | `git bundle create` of `HEAD` + `refs/heads/main` for zero-credential joins |
| `/api/state` | Full snapshot: `lobby` (local repo path stripped), `members`, `bots` (+online <45s), `tasks` (no `patch`/`claim_seq`), last 80 `events`, last 40 `notes`, `brief` (`has_image`), `ideas`, `auto` |
| `/api/git` | Member token required (401 `join first`): live git state of the host checkout — `repo`, `branch`, `detached`, `head`, `short`, `upstream`, `ahead`, `behind`, `clean`, `dirty` (paths), `dirty_files` (`code`, `path`, `staged`, `unstaged`, `untracked`, `conflict`), `conflicts`, `operation` |
| `/api/events` | SSE: HTTP/1.1 chunked, `Content-Type: text/event-stream`, initial `: lobby <name>`, then `data: <json>` events; `: ping` every 15s |
| `/api/claim?bot=NAME` | 401 no token, 400 no bot, 204 none claimable, 200 claimed task JSON including `claim_seq` |

`GET /api/claim` creates the bot row on first use (emits `bot.joined`), reaps expired leases,
skips tasks with unmerged deps or conflicting touches, and fences the claim with
`claim_seq = COALESCE(claim_seq,0)+1`.

### POST

| path | auth | body / behaviour |
|---|---|---|
| `/api/join` | none | `{"name"}` (trimmed ≤40) → `{token, lobby:{name,goal,verify}}`; 400 empty |
| `/api/bot` | member | `{"id","name?"}`; id `host` is refused to members (400); upserts `last_seen` → `{ok, lobby:{name,goal,verify,repo_url,lease_secs}}` |
| `/api/heartbeat` | member | `{"bot","status?"}` trims bot → `{ok}` |
| `/api/claim/heartbeat` | member | `{"task","bot","claim"}`; claim required (409); must match claimed task/claimant/claim_seq → 200 or 409 |
| `/api/submit` | member | `{"task","bot","branch","claim","summary","patch"?}`; fences, moves to `submitted`, emits `task.submitted` → `{ok,state:"submitted"}` |
| `/api/fail` | member | `{"task","bot","claim","reason"?}`; fences, rejects (attempt+1; block at max attempts) → `{ok}` |
| `/api/requeue` | member | `{"task"}`; only `blocked` (409 otherwise), resets attempts=0, bumps claim_seq, emits `task.requeued` |
| `/api/task` | member | `{"title","spec","accept","touches","deps","priority"}`; touches string/array/absent → normalised list or `["*"]`; invalid → 400 |
| `/api/plan` | member (+host under `--host-writes-only`) | `{"goal"?, "profile"?}`; invalid profile 400, no goal 400, 409 planner disabled, 409 plan in progress, 502 planner error; returns `{added,errors,keys}` and emits `plan.added` |
| `/api/note` | member | `{"text","bot"?}`; author from bot (trimmed ≤60) or member; `host` reserved for host (403) |
| `/api/invite` | member (+host under host-writes-only) | `{"note"?}` → `{code, link:"/i/<code>", uses:0}` |
| `/api/invite/redeem` | none | `{"code","name"?}`; normalises code; default name `guest-<3>`; 404 unknown/revoked; returns same shape as join |
| `/api/brief` | member (+host under host-writes-only) | text/link `{kind:"text"|"link", body}` or image `{kind:"image", data_url:"data:image/<type>;base64,<b64>", body?}`; image types png/jpeg/jpg/gif/webp only, ≤4 MB decoded, empty base64 rejected; emits `brief.added` |
| `/api/idea` | member | `{"text"}` → `{id, state:"pending"}`; emits `idea.created` (wakes brain) |
| `/api/brain` | member (+host under host-writes-only) | `{"profile"?}`; invalid profile 400, 409 brain disabled, runs one forced pass, 409 if already thinking, 502 error; emits `brain.tick`; returns `{ideas,tasks,errors,...}` |
| `/api/toggles` (GET) | none | returns `{planner, brain, auto_mode, defaults}` — effective per-lobby toggles (all ON by default) and the startup defaults |
| `/api/toggles` (POST) | host | `{"planner"?, "brain"?, "auto_mode"?}` booleans only; unknown key or non-boolean 400, member 403, no token 401; persists in meta, emits `toggles.updated`, returns the new state `{planner, brain, auto_mode, defaults}`; applies at once (brain disabled = tick skips silently, planner disabled = `/api/plan` 409, auto off = no auto rounds) |
| `/api/auto/resume` | member (+host under host-writes-only) | requires auto mode on (409) and a non-running state (409 otherwise); clears state/streak, adds `--auto-resume-rounds` to budget, sets `auto_chat_floor`, emits `auto.resumed`, wakes brain |

Other methods return 405.

## Event kinds

`lobby.opened`, `member.joined`, `bot.joined`, `task.created`, `task.claimed`, `task.submitted`,
`task.rejected`, `task.merged`, `task.reaped`, `task.requeued`, `note`, `invite.created`,
`brief.added`, `idea.created`, `idea.judged`, `plan.added`, `brain.tick`, `brain.error`, `toggles.updated`,
`auto.resumed`, `auto.done_refused`, `lobby.done`, `lobby.stalled`, `lobby.paused`.

## Database

SQLite file `<state>/lobby.db`, WAL mode, same schema as Python `lobby.py` (see
`crates/lobby-core/src/store.rs`). Startup adds `patch` and `claim_seq` columns to older task
tables. State dir mode 0700, DB and host token mode 0600.
