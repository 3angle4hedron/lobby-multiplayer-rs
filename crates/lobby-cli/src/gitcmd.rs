//! `lobby git status|sync` — git awareness for the shared repo, on the host or a member's
//! clone. `status` reports branch, tracking, ahead/behind, dirty paths, conflicts and an
//! in-progress operation. `sync` is a local-first pull: fetch the shared branch, keep local
//! edits (stash only the paths upstream also changed), fast-forward or rebase, and name any
//! conflicting paths instead of losing work.

use lobby_core::gitstate::{self, SyncAction};
use lobby_gate::{divergence, git, status_json, status_of};
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};

pub struct GitStatusArgs {
    pub repo: String,
    pub json: bool,
}

pub struct GitSyncArgs {
    pub repo: String,
    pub remote: String,
    pub branch: String,
    pub json: bool,
}

fn expand(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        format!("{}/{}", std::env::var("HOME").unwrap_or_else(|_| ".".into()), rest)
    } else {
        p.to_string()
    }
}

fn resolve_repo(raw: &str) -> Result<PathBuf, String> {
    let p = std::fs::canonicalize(expand(raw)).map_err(|e| format!("{raw}: {e}"))?;
    if !p.join(".git").exists() {
        return Err(format!("{} is not a git working tree", p.display()));
    }
    Ok(p)
}

fn git_s(repo: &Path, args: &[&str]) -> String {
    git(args, repo).stdout.trim().to_string()
}

/// `lobby git status --repo DIR [--json]`
pub fn run_status(a: &GitStatusArgs) -> i32 {
    let repo = match resolve_repo(&a.repo) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("lobby git: {e}");
            return 2;
        }
    };
    let v = status_json(&repo);
    if a.json {
        println!("{v}");
        return 0;
    }
    let branch = if v["detached"].as_bool().unwrap_or(false) {
        "detached HEAD".to_string()
    } else {
        v["branch"].as_str().unwrap_or("").to_string()
    };
    let short = v["short"].as_str().unwrap_or("");
    println!("repo {}", repo.display());
    println!("branch {branch}{}", if short.is_empty() { String::new() } else { format!(" @ {short}") });
    let upstream = v["upstream"].as_str().unwrap_or("");
    if upstream.is_empty() {
        println!("tracking (none)");
    } else {
        println!(
            "tracking {upstream} (+{} ahead, -{} behind)",
            v["ahead"].as_u64().unwrap_or(0),
            v["behind"].as_u64().unwrap_or(0)
        );
    }
    let op = v["operation"].as_str().unwrap_or("");
    if !op.is_empty() {
        println!("operation: {op} in progress");
    }
    let dirty: Vec<String> = serde_json::from_value(v["dirty"].clone()).unwrap_or_default();
    if dirty.is_empty() {
        println!("working tree clean");
    } else {
        println!("working tree: {} changed", dirty.len());
        for d in dirty.iter().take(20) {
            println!("  {d}");
        }
        if dirty.len() > 20 {
            println!("  … {} more", dirty.len() - 20);
        }
    }
    let conflicts: Vec<String> = serde_json::from_value(v["conflicts"].clone()).unwrap_or_default();
    if !conflicts.is_empty() {
        println!("conflicts: {}", conflicts.join(", "));
    }
    0
}

fn conflict_list(repo: &Path, text: &str) -> Vec<String> {
    let idx: Vec<String> = git(&["-C", &repo.to_string_lossy(), "diff", "--name-only", "--diff-filter=U"], repo)
        .stdout
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    if idx.is_empty() {
        gitstate::parse_conflict_lines(text)
    } else {
        idx
    }
}

/// `lobby git sync --repo DIR [--remote origin] [--branch main] [--json]`
pub fn run_sync(a: &GitSyncArgs) -> i32 {
    let repo = match resolve_repo(&a.repo) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("lobby git: {e}");
            return 2;
        }
    };
    let repo_s = repo.to_string_lossy().to_string();
    let st = status_of(&repo);
    let branch = if !a.branch.trim().is_empty() {
        a.branch.trim().to_string()
    } else if st.detached || st.branch.is_empty() {
        eprintln!("lobby git sync: detached HEAD or unborn branch — pass --branch");
        return 2;
    } else {
        st.branch.clone()
    };
    let remote = a.remote.trim().to_string();
    let remote = if remote.is_empty() { "origin".to_string() } else { remote };

    let f = git(&["-C", &repo_s, "fetch", &remote, &branch], &repo);
    if f.timed_out {
        return sync_result(
            a,
            &repo,
            &branch,
            &remote,
            json!({"ok": false, "action": "blocked", "message": format!("fetch {remote} {branch} timed out after 180s")}),
            2,
        );
    }
    if f.code != 0 {
        return sync_result(
            a,
            &repo,
            &branch,
            &remote,
            json!({"ok": false, "action": "blocked", "message": format!("fetch {remote} {branch} failed: {}", lobby_gate::tail(&f.stderr, 600))}),
            2,
        );
    }
    let head = git_s(&repo, &["-C", &repo_s, "rev-parse", "HEAD"]);
    let fetch_head = git_s(&repo, &["-C", &repo_s, "rev-parse", "FETCH_HEAD"]);
    let (ahead, behind) = divergence(&repo, "HEAD", "FETCH_HEAD");
    // Three-dot diff: only what upstream changed since the merge base, never local-only commits.
    let range = format!("{head}...{fetch_head}");
    let upstream_changed: Vec<String> = git_s(&repo, &["-C", &repo_s, "diff", "--name-only", &range])
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let plan = gitstate::sync_plan(&upstream_changed, &gitstate::dirty_paths(&st));
    let action = gitstate::plan_sync(&st, ahead, behind, &upstream_changed);
    let rebase = matches!(&action, SyncAction::Rebase { .. });

    let mut out = json!({
        "repo": repo_s, "branch": branch, "remote": remote,
        "head": head, "fetched": fetch_head, "ahead": ahead, "behind": behind,
        "needed": plan.needed, "conflicts": plan.conflicts,
    });

    match action {
        SyncAction::Blocked(reason) => {
            out["ok"] = json!(false);
            out["action"] = json!("blocked");
            out["message"] = json!(reason);
            sync_result(a, &repo, &branch, &remote, out, 1)
        }
        SyncAction::UpToDate => {
            out["ok"] = json!(true);
            out["action"] = json!("up_to_date");
            out["message"] = json!(format!("{branch} is up to date with {remote}/{branch}"));
            sync_result(a, &repo, &branch, &remote, out, 0)
        }
        SyncAction::FastForward { stash } | SyncAction::Rebase { stash } => {
            let label = if rebase { "rebase" } else { "fast_forward" };
            let mut stashed = false;
            if !stash.is_empty() {
                // An explicit identity: `git stash` writes commits and must work on a machine
                // with no global git user configured (CI runners, fresh accounts).
                let mut args: Vec<String> = vec![
                    "-C".into(),
                    repo_s.clone(),
                    "-c".into(),
                    "user.name=lobby".into(),
                    "-c".into(),
                    "user.email=bot@lobby.local".into(),
                    "stash".into(),
                    "push".into(),
                    "-u".into(),
                    "-m".into(),
                    format!("lobby git sync {}", lobby_core::store::now()),
                    "--".into(),
                ];
                args.extend(stash.iter().cloned());
                let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                let s = git(&argv, &repo);
                if s.code != 0 {
                    out["ok"] = json!(false);
                    out["action"] = json!(label);
                    out["message"] =
                        json!(format!("could not stash local edits: {}", lobby_gate::tail(&s.stderr, 600)));
                    return sync_result(a, &repo, &branch, &remote, out, 1);
                }
                stashed = true;
            }
            let move_out = if rebase {
                git(
                    &[
                        "-C",
                        &repo_s,
                        "-c",
                        "user.name=lobby",
                        "-c",
                        "user.email=bot@lobby.local",
                        "rebase",
                        "FETCH_HEAD",
                    ],
                    &repo,
                )
            } else {
                git(&["-C", &repo_s, "merge", "--ff-only", "FETCH_HEAD"], &repo)
            };
            if move_out.code != 0 {
                let mut paths = conflict_list(&repo, &format!("{}{}", move_out.stdout, move_out.stderr));
                if rebase {
                    let _ = git(&["-C", &repo_s, "rebase", "--abort"], &repo);
                }
                if stashed {
                    // put the local edits back so the tree is exactly as the user left it
                    let _ = git(
                        &["-C", &repo_s, "-c", "user.name=lobby", "-c", "user.email=bot@lobby.local", "stash", "pop"],
                        &repo,
                    );
                }
                if paths.is_empty() {
                    paths = stash.clone();
                }
                out["ok"] = json!(false);
                out["action"] = json!(label);
                out["conflict_paths"] = json!(paths);
                out["stashed"] = json!(if stashed { stash.clone() } else { Vec::<String>::new() });
                let detail = lobby_gate::tail(&format!("{}{}", move_out.stdout, move_out.stderr), 400);
                out["message"] = json!(if paths.is_empty() {
                    format!(
                        "{} of {branch} failed: {}",
                        if rebase { "rebase" } else { "fast-forward" },
                        if detail.is_empty() { "unknown error".to_string() } else { detail }
                    )
                } else {
                    format!(
                        "{} of {branch} conflicted with local work in: {}",
                        if rebase { "rebase" } else { "fast-forward" },
                        paths.join(", ")
                    )
                });
                return sync_result(a, &repo, &branch, &remote, out, 1);
            }
            let mut pop_conflicts: Vec<String> = Vec::new();
            if stashed {
                let pop = git(
                    &["-C", &repo_s, "-c", "user.name=lobby", "-c", "user.email=bot@lobby.local", "stash", "pop"],
                    &repo,
                );
                if pop.code != 0 {
                    pop_conflicts = conflict_list(&repo, &format!("{}{}", pop.stdout, pop.stderr));
                    // An untracked local file that upstream also added is not an unmerged index
                    // entry ("already exists, no checkout"), so include every stashed path.
                    for p in &stash {
                        if !pop_conflicts.contains(p) {
                            pop_conflicts.push(p.clone());
                        }
                    }
                    out["stash_error"] = json!(lobby_gate::tail(&pop.stderr, 400));
                }
            }
            out["stashed"] = json!(if stashed { stash.clone() } else { Vec::<String>::new() });
            if pop_conflicts.is_empty() {
                out["ok"] = json!(true);
                out["action"] = json!(label);
                out["message"] = json!(format!(
                    "{label} to {remote}/{branch}: {} file(s) synced, {} local edit(s) kept",
                    plan.needed.len(),
                    plan.conflicts.len()
                ));
                sync_result(a, &repo, &branch, &remote, out, 0)
            } else {
                out["ok"] = json!(false);
                out["action"] = json!(label);
                out["conflict_paths"] = json!(pop_conflicts);
                out["message"] = json!(format!(
                    "local edits conflict with {remote}/{branch} in: {} — local copy kept in the stash (git stash list); resolve, then `git stash drop`",
                    pop_conflicts.join(", ")
                ));
                sync_result(a, &repo, &branch, &remote, out, 1)
            }
        }
    }
}

fn sync_result(a: &GitSyncArgs, repo: &Path, branch: &str, remote: &str, mut out: Json, code: i32) -> i32 {
    if a.json {
        println!("{out}");
        return code;
    }
    let ok = out["ok"].as_bool().unwrap_or(false);
    let msg = out["message"].as_str().unwrap_or("").to_string();
    if ok {
        println!("[lobby git] {} {branch} ({remote}): {msg}", out["action"].as_str().unwrap_or(""));
    } else {
        println!("[lobby git] {} {branch} ({remote}): {msg}", out["action"].as_str().unwrap_or("sync"));
    }
    let needed: Vec<String> = serde_json::from_value(out["needed"].clone()).unwrap_or_default();
    if !needed.is_empty() {
        println!("  synced: {}", needed.join(", "));
    }
    let stashed: Vec<String> = serde_json::from_value(out["stashed"].clone()).unwrap_or_default();
    if !stashed.is_empty() {
        println!("  local-first (stashed, then merged back): {}", stashed.join(", "));
    }
    if let Some(c) = out.get_mut("conflict_paths") {
        let paths: Vec<String> = serde_json::from_value(c.clone()).unwrap_or_default();
        if !paths.is_empty() {
            println!("  conflict: {}", paths.join(", "));
        }
    }
    let _ = (repo, branch, remote);
    code
}
