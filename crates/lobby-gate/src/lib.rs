//! The merge gate: run a task's accept command (or the lobby `--verify`) in a throwaway
//! worktree, enforce the touches list, merge to main and push. Direct port of `lobby.py`'s
//! `git`, `_tail`, `gate_check`, `integrate`, `verify_main` and the worktree half of
//! `run_planner` / `_run_agent`.

use lobby_core::gitstate;
use lobby_core::proc::{run_program, run_shell, Out};
use lobby_core::tasks::touches_cover;
use lobby_core::App;
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};

pub fn tail(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let total = s.chars().count();
        s.chars().skip(total - n).collect()
    }
}

/// `git …` in `cwd`, 180 s timeout, never prompting for credentials.
pub fn git(args: &[&str], cwd: &Path) -> Out {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    match run_program("git", &owned, cwd, None, &[], 180, true) {
        Ok(o) => o,
        Err(e) => Out { code: 127, stdout: String::new(), stderr: e.to_string(), timed_out: false },
    }
}

/// In-progress git operation for a checkout: `rebase`, `merge`, `cherry-pick`, `revert`,
/// `bisect` or `""`. `.git` may be a file in a worktree, so ask git for the git dir.
pub fn operation_of(repo: &Path) -> String {
    let repo_s = repo.to_string_lossy().to_string();
    let gd = git(&["-C", &repo_s, "rev-parse", "--git-dir"], repo).stdout.trim().to_string();
    if gd.is_empty() {
        return String::new();
    }
    let gd = if Path::new(&gd).is_absolute() { PathBuf::from(&gd) } else { repo.join(&gd) };
    let has = |name: &str| gd.join(name).exists();
    if gd.join("rebase-merge").exists() || gd.join("rebase-apply").exists() {
        "rebase".into()
    } else if has("MERGE_HEAD") {
        "merge".into()
    } else if has("CHERRY_PICK_HEAD") {
        "cherry-pick".into()
    } else if has("REVERT_HEAD") {
        "revert".into()
    } else if has("BISECT_LOG") {
        "bisect".into()
    } else {
        String::new()
    }
}

/// Live git state of the shared checkout (branch, tracking, ahead/behind, dirty paths,
/// conflicts, in-progress operation).
pub fn status_of(repo: &Path) -> gitstate::Status {
    let repo_s = repo.to_string_lossy().to_string();
    let out = git(&["-C", &repo_s, "status", "--porcelain=v2", "--branch", "--untracked-files=all"], repo);
    let mut st = gitstate::parse_status_v2(&out.stdout);
    st.operation = operation_of(repo);
    st
}

/// `ahead`/`behind` counts of `a` relative to `b` (`git rev-list --left-right --count a...b`).
pub fn divergence(repo: &Path, a: &str, b: &str) -> (u32, u32) {
    let spec = format!("{a}...{b}");
    let out = git(&["-C", &repo.to_string_lossy(), "rev-list", "--left-right", "--count", &spec], repo);
    let mut it = out.stdout.split_whitespace();
    let ahead = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let behind = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (ahead, behind)
}

/// `status_of` as the JSON the CLI and `/api/git` serve.
pub fn status_json(repo: &Path) -> Json {
    let st = status_of(repo);
    let dirty = gitstate::dirty_paths(&st);
    let conflicts = gitstate::conflict_paths(&st);
    json!({
        "repo": repo.to_string_lossy(),
        "branch": st.branch,
        "detached": st.detached,
        "head": st.head,
        "short": st.head.chars().take(7).collect::<String>(),
        "upstream": st.upstream,
        "ahead": st.ahead,
        "behind": st.behind,
        "clean": dirty.is_empty(),
        "dirty": dirty,
        "dirty_files": st.dirty.iter().map(|d| json!({
            "code": d.code, "path": d.path, "staged": d.staged, "unstaged": d.unstaged,
            "untracked": d.untracked, "conflict": d.conflict
        })).collect::<Vec<_>>(),
        "conflicts": conflicts,
        "operation": st.operation,
    })
}

/// Unmerged paths in a checkout, from the index; falls back to parsing git's
/// `CONFLICT (...)` lines when the index has no unmerged entries (e.g. after `am`).
fn conflict_paths(repo: &Path, out: &Out) -> Vec<String> {
    let repo_s = repo.to_string_lossy().to_string();
    let idx: Vec<String> = git(&["-C", &repo_s, "diff", "--name-only", "--diff-filter=U"], repo)
        .stdout
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    if !idx.is_empty() {
        return idx;
    }
    gitstate::parse_conflict_lines(&format!("{}{}", out.stdout, out.stderr))
}

/// A merge/am failure message that names the conflicting files.
fn merge_failure(prefix: &str, paths: &[String], out: &Out) -> String {
    let msg = tail(&format!("{}{}", out.stdout, out.stderr), 1200);
    if paths.is_empty() {
        format!("{prefix}: {msg}")
    } else {
        format!("{prefix} (conflict in {}): {msg}", paths.join(", "))
    }
}

/// Result of pushing the gate's local `main`.
pub enum PushResult {
    Pushed,
    /// The merge landed locally but origin refused the push (auth, hook, network).
    MergedNotPushed(String),
    /// origin/main moved while the gate worked and merging it conflicted. Local main was reset
    /// to origin/main so the next task starts clean; the task goes back to the pool.
    Conflict(String),
}

/// Push the gate's local `main` to origin. When origin moved while the gate worked (a live
/// shared repo), merge origin/main and retry once; a conflict is reported by path and local
/// main is reset to origin/main.
fn push_main(repo: &Path) -> PushResult {
    let p = git(&["push", "origin", "HEAD:main"], repo);
    if p.code == 0 {
        return PushResult::Pushed;
    }
    let kind = gitstate::classify_push(p.code, &format!("{}{}", p.stdout, p.stderr));
    if kind != "non_fast_forward" {
        return PushResult::MergedNotPushed(format!("merged locally but push failed: {}", tail(&p.stderr, 800)));
    }
    let f = git(&["fetch", "origin", "main"], repo);
    if f.code != 0 {
        return PushResult::MergedNotPushed(format!(
            "merged locally but push failed (fetch origin main: {})",
            tail(&f.stderr, 800)
        ));
    }
    let m = git(
        &[
            "-c",
            "user.name=lobby",
            "-c",
            "user.email=lobby@localhost",
            "merge",
            "--no-edit",
            "-m",
            "lobby: sync origin main",
            "FETCH_HEAD",
        ],
        repo,
    );
    if m.code != 0 {
        let paths = conflict_paths(repo, &m);
        let _ = git(&["merge", "--abort"], repo);
        // Leave local main exactly at origin/main: the task retries on top of the new main.
        let _ = git(&["reset", "--hard", "FETCH_HEAD"], repo);
        return PushResult::Conflict(merge_failure("origin/main moved and conflicted with the gate merge", &paths, &m));
    }
    let p2 = git(&["push", "origin", "HEAD:main"], repo);
    if p2.code != 0 {
        return PushResult::MergedNotPushed(format!("merged locally but push failed: {}", tail(&p2.stderr, 800)));
    }
    PushResult::Pushed
}

fn finish_push(repo: &Path) -> (bool, String) {
    match push_main(repo) {
        PushResult::Pushed => (true, String::new()),
        PushResult::MergedNotPushed(m) => (true, m),
        PushResult::Conflict(m) => (false, m),
    }
}

pub fn scratch_dir(prefix: &str) -> PathBuf {
    let mut p =
        std::env::temp_dir().join(format!("{prefix}{}-{}", std::process::id(), lobby_core::store::random_hex(4)));
    let _ = std::fs::create_dir_all(&p);
    p = p.canonicalize().unwrap_or(p);
    // Windows canonicalize() returns a verbatim path (`\\?\C:\...`) that git and
    // other child tools reject ("could not create leading directories"); strip it.
    #[cfg(windows)]
    {
        p = strip_verbatim(p);
    }
    p
}

/// Drops the `\\?\` verbatim prefix Windows canonicalize() adds, so child tools (git)
/// accept the path. UNC verbatim paths (`\\?\UNC\server\share`) map back to `\\server\share`.
#[cfg(windows)]
fn strip_verbatim(p: std::path::PathBuf) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return std::path::PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return std::path::PathBuf::from(rest);
    }
    p
}

fn title_of(t: &Json) -> String {
    t["title"].as_str().unwrap_or("").to_string()
}

fn id_of(t: &Json) -> i64 {
    t["id"].as_i64().unwrap_or(0)
}

fn touches_of(t: &Json) -> Vec<String> {
    serde_json::from_value::<Vec<String>>(t["touches"].clone()).unwrap_or_else(|_| vec!["*".into()])
}

/// The merge gate. Runs the task's own accept command (or the lobby `--verify` when the task has
/// none) in the candidate worktree, then ALSO runs the lobby `--verify` whenever the task shipped
/// a different accept — a narrow task check must not land a change that breaks the rest of the
/// repo. Returns "" or the failure message.
pub fn gate_check(app: &App, wt: &Path, t: &Json) -> String {
    let cfg = &app.cfg;
    let verify = cfg.verify.trim().to_string();
    if cfg.gate_verify_only && verify.is_empty() {
        return "gate misconfigured: --gate-verify-only needs --verify".into();
    }
    let cmd = if cfg.gate_verify_only {
        String::new()
    } else {
        let a = t["accept"].as_str().unwrap_or("").trim().to_string();
        if a.is_empty() {
            verify.clone()
        } else {
            a
        }
    };
    if !cmd.is_empty() {
        match run_shell(&cmd, wt, None, &[], cfg.verify_timeout) {
            Ok(p) => {
                if p.timed_out {
                    return format!("acceptance timed out after {}s", cfg.verify_timeout);
                }
                if p.code != 0 {
                    return format!(
                        "acceptance failed (exit {}): {}",
                        p.code,
                        tail(&format!("{}\n{}", p.stdout, p.stderr), 1200)
                    );
                }
            }
            Err(e) => return format!("acceptance failed to start: {e}"),
        }
    }
    if !verify.is_empty() && verify != cmd {
        match run_shell(&verify, wt, None, &[], cfg.verify_timeout) {
            Ok(p) => {
                if p.timed_out {
                    return format!("repo verify timed out after {}s", cfg.verify_timeout);
                }
                if p.code != 0 {
                    return format!(
                        "repo verify failed after task acceptance (exit {}): {}",
                        p.code,
                        tail(&format!("{}\n{}", p.stdout, p.stderr), 1200)
                    );
                }
            }
            Err(e) => return format!("repo verify failed to start: {e}"),
        }
    }
    String::new()
}

fn split_paths(s: &str) -> Vec<String> {
    s.split_whitespace().map(|x| x.to_string()).collect()
}

/// Fetch the task branch (or apply its patch), run the gate on it, merge to main if green.
pub fn integrate(app: &App, t: &Json) -> (bool, String) {
    let repo = app.cfg.repo.clone();
    let tmp = scratch_dir("lobby-verify-");
    let wt = tmp.join("wt");
    let result = integrate_inner(app, t, &repo, &tmp, &wt);
    let _ = git(&["worktree", "remove", "--force", &wt.to_string_lossy()], &repo);
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

fn integrate_inner(app: &App, t: &Json, repo: &Path, tmp: &Path, wt: &Path) -> (bool, String) {
    let tid = id_of(t);
    let title = title_of(t);
    let touches = touches_of(t);
    let merge_msg = format!("lobby #{tid}: {title}");
    let wt_s = wt.to_string_lossy().to_string();

    let patch = t["patch"].as_str().filter(|s| !s.is_empty());
    if let Some(patch) = patch {
        // The worker had no repo credentials: its diff arrived as a git patch. Apply it to
        // current origin main here, on the host that does have push rights.
        let f = git(&["fetch", "origin", "main"], repo);
        if f.code != 0 {
            return (false, format!("fetch main failed: {}", tail(&f.stderr, 800)));
        }
        let add = git(&["worktree", "add", "--detach", &wt_s, "FETCH_HEAD"], repo);
        if add.code != 0 {
            return (false, format!("worktree add failed: {}", tail(&add.stderr, 800)));
        }
        let base = git(&["rev-parse", "HEAD"], wt).stdout.trim().to_string();
        let pf = tmp.join("submission.patch");
        if let Err(e) = std::fs::write(&pf, patch) {
            return (false, format!("could not write patch: {e}"));
        }
        let pf_s = pf.to_string_lossy().to_string();
        let am = git(&["-c", "user.name=lobby", "-c", "user.email=lobby@localhost", "am", "--3way", &pf_s], wt);
        if am.code != 0 {
            let paths = conflict_paths(wt, &am);
            let _ = git(&["am", "--abort"], wt);
            return (false, merge_failure("patch did not apply to main", &paths, &am));
        }
        let changed = split_paths(&git(&["diff", "--name-only", &base, "HEAD"], wt).stdout);
        let outside = touches_cover(&touches, &changed);
        if !outside.is_empty() {
            return (
                false,
                format!(
                    "changed files outside this task's touches: {}",
                    outside.iter().take(12).cloned().collect::<Vec<_>>().join(", ")
                ),
            );
        }
        let rev = git(&["rev-parse", "HEAD"], wt).stdout.trim().to_string();
        let err = gate_check(app, wt, t);
        if !err.is_empty() {
            return (false, err);
        }
        let _ = git(&["worktree", "remove", "--force", &wt_s], repo);
        let m = git(
            &[
                "-c",
                "user.name=lobby",
                "-c",
                "user.email=lobby@localhost",
                "merge",
                "--no-ff",
                "--no-edit",
                "-m",
                &merge_msg,
                &rev,
            ],
            repo,
        );
        if m.code != 0 {
            let paths = conflict_paths(repo, &m);
            let _ = git(&["merge", "--abort"], repo);
            return (false, merge_failure("merge failed", &paths, &m));
        }
        return finish_push(repo);
    }

    let branch = t["branch"].as_str().unwrap_or("").to_string();
    let f = git(&["fetch", "origin", &branch], repo);
    if f.code != 0 {
        let l = git(&["fetch", "origin", &format!("+refs/heads/{branch}:refs/lobby/{branch}")], repo);
        if l.code != 0 {
            let msg = if !f.stderr.trim().is_empty() { &f.stderr } else { &l.stderr };
            return (false, format!("fetch failed: {}", tail(msg, 800)));
        }
    }
    let add = git(&["worktree", "add", "--detach", &wt_s, "FETCH_HEAD"], repo);
    if add.code != 0 {
        return (false, format!("worktree add failed: {}", tail(&add.stderr, 800)));
    }
    let base = git(&["merge-base", "FETCH_HEAD", "main"], repo).stdout.trim().to_string();
    let changed = if base.is_empty() {
        Vec::new()
    } else {
        split_paths(&git(&["diff", "--name-only", &base, "FETCH_HEAD"], repo).stdout)
    };
    let outside = touches_cover(&touches, &changed);
    if !outside.is_empty() {
        return (
            false,
            format!(
                "changed files outside this task's touches: {}",
                outside.iter().take(12).cloned().collect::<Vec<_>>().join(", ")
            ),
        );
    }
    let err = gate_check(app, wt, t);
    if !err.is_empty() {
        return (false, err);
    }
    let _ = git(&["worktree", "remove", "--force", &wt_s], repo);
    let m = git(
        &[
            "-c",
            "user.name=lobby",
            "-c",
            "user.email=lobby@localhost",
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            &merge_msg,
            "FETCH_HEAD",
        ],
        repo,
    );
    if m.code != 0 {
        let paths = conflict_paths(repo, &m);
        let _ = git(&["merge", "--abort"], repo);
        return (false, merge_failure("merge failed", &paths, &m));
    }
    finish_push(repo)
}

/// Run the lobby `--verify` against current main in a throwaway worktree.
/// `""` = pass or no verify.
pub fn verify_main(app: &App) -> String {
    let v = app.cfg.verify.trim().to_string();
    if v.is_empty() {
        return String::new();
    }
    let repo = &app.cfg.repo;
    let tmp = scratch_dir("lobby-done-");
    let wt = tmp.join("wt");
    let wt_s = wt.to_string_lossy().to_string();
    let add = git(&["worktree", "add", "--detach", &wt_s, "HEAD"], repo);
    let out = if add.code != 0 {
        format!("could not check out main to verify: {}", tail(&add.stderr, 300))
    } else {
        match run_shell(&v, &wt, None, &[], app.cfg.verify_timeout) {
            Ok(p) => {
                if p.timed_out {
                    format!("verify timed out after {}s", app.cfg.verify_timeout)
                } else if p.code != 0 {
                    // Keep the exit code in the message: empty output must not read as a pass.
                    format!("verify exited {}: {}", p.code, tail(&format!("{}\n{}", p.stdout, p.stderr), 600))
                } else {
                    String::new()
                }
            }
            Err(e) => format!("verify failed to start: {e}"),
        }
    };
    let _ = git(&["worktree", "remove", "--force", &wt_s], repo);
    let _ = std::fs::remove_dir_all(&tmp);
    out
}

/// A detached throwaway worktree at HEAD for running an agent (planner / brain). Returns
/// `(root_dir, cwd)` where `cwd` is the worktree, or the repo itself when HEAD has no commit.
pub fn agent_worktree(app: &App, prefix: &str) -> (PathBuf, PathBuf, bool) {
    let repo = app.cfg.repo.clone();
    let tmp = scratch_dir(prefix);
    let wt = tmp.join("wt");
    let add = git(&["worktree", "add", "--detach", &wt.to_string_lossy(), "HEAD"], &repo);
    if add.code == 0 {
        (tmp, wt, true)
    } else {
        (tmp, repo, false)
    }
}

pub fn agent_worktree_cleanup(app: &App, root: &Path, wt: &Path, had_wt: bool) {
    if had_wt {
        let _ = git(&["worktree", "remove", "--force", &wt.to_string_lossy()], &app.cfg.repo);
    }
    let _ = std::fs::remove_dir_all(root);
}
