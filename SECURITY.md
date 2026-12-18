# Security policy

## Reporting a vulnerability

Please report it **privately**, not in a public issue: go to the **Security** tab of this
repository, choose **Report a vulnerability**, and fill in the form.

Include what happens, the steps to reproduce it (command, request, or task payload), and the
version / commit.

## What is in scope

- `lobby` HTTP server: request parsing, the 12 MB JSON body cap, path handling, brief image
  upload and `/raw` serving (nosniff + CSP sandbox), the `/lobby` binary endpoint,
  `/repo.bundle`.
- Tokens: member tokens, invite codes, the host code (`<state>/host.token`, 0600). The host
  code must never appear in `/api/state`, events, the page or the binary.
- The gate: shell execution of `accept` / `verify`, worktree isolation, touches enforcement,
  merge into main.
- The worker: cloning, worktree handling, touch enforcement on its own commit, patch submit.

## What is not a vulnerability by itself

- The lobby HTTP port is open: any visitor can read `/api/state`, join and add tasks. Host a
  lobby for people you invited (Tailscale or a tunnel), and tick the public-link options
  (`--host-writes-only`, which implies `--gate-verify-only`) so member-authored `accept`
  commands never run on the host.
- `--host-writes-only` off (the default) is permissive on purpose: a task's own `accept`
  command runs on the host. That is the private-box mode.
- `/repo.bundle` and `/lobby` are unauthenticated: anyone who can reach the lobby URL gets
  `main` and the server binary — the same thing joining gives away by design.
- `git` output and model output are shown to the host on the console; that is the console.
