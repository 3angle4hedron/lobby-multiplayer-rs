//! Git awareness for a live shared repo: parse `git status --porcelain=v2 --branch`, decide
//! what a local-first sync should bring in and what conflicts, and classify push/merge
//! failures. Pure functions only — the plumbing that runs `git` lives in `lobby-gate`.
//!
//! The two decisions the plumbing asks (`sync_plan`, `classify_push`) are mirrored by the
//! Rattle core (`rattle/core/src/main.rt`, `GIT1` wire) and held to the same vectors and
//! differential sweep as the task rules.

/// One changed path from `git status --porcelain=v2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirty {
    /// Two-character XY status code, e.g. `" M"`, `"M "`, `"??"`, `"UU"`.
    pub code: String,
    pub path: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflict: bool,
}

/// Parsed working-tree + branch state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// Current branch, `""` when detached or unborn.
    pub branch: String,
    pub detached: bool,
    /// Full object id of HEAD (`""` on an unborn branch).
    pub head: String,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: Vec<Dirty>,
    /// `"merge"`, `"rebase"`, `"cherry-pick"`, `"revert"` or `""`.
    pub operation: String,
}

/// What a sync of the shared branch needs to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncAction {
    UpToDate,
    /// Fast-forward to the fetched upstream, stashing these locally modified paths first
    /// (they are the ones upstream also changed).
    FastForward {
        stash: Vec<String>,
    },
    /// Local commits plus new upstream commits: rebase onto upstream, stashing these paths.
    Rebase {
        stash: Vec<String>,
    },
    /// Cannot sync safely; the string names the reason.
    Blocked(String),
}

/// Result of a local-first sync plan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncPlan {
    pub pull: bool,
    /// Upstream-changed paths that are clean locally: take the upstream version.
    pub needed: Vec<String>,
    /// Upstream-changed paths that are also locally modified: keep local first, then merge.
    pub conflicts: Vec<String>,
}

/// `DD AU UD UA DU AA UU` are the unmerged (conflict) XY codes of `git status`.
pub fn is_conflict_xy(xy: &str) -> bool {
    matches!(xy, "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU")
}

fn push_dirty(out: &mut Vec<Dirty>, code: &str, path: &str) {
    // Porcelain v2 uses `.` for an unchanged column (`1 .M ...` = unstaged edit,
    // `1 M. ...` = staged edit); porcelain v1 uses a space. Accept both.
    let is_set = |c: u8| c != b' ' && c != b'.' && c != b'?';
    let staged = code.as_bytes().first().map(|c| is_set(*c)).unwrap_or(false);
    let unstaged = code.as_bytes().get(1).map(|c| is_set(*c)).unwrap_or(false);
    out.push(Dirty {
        code: code.to_string(),
        path: path.to_string(),
        staged,
        unstaged,
        untracked: code == "??",
        conflict: is_conflict_xy(code),
    });
}

/// Parse `git status --porcelain=v2 --branch --untracked-files=all` output.
pub fn parse_status_v2(text: &str) -> Status {
    let mut st = Status::default();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("# branch.oid ") {
            st.head = if rest == "(initial)" { String::new() } else { rest.trim().to_string() };
        } else if let Some(rest) = line.strip_prefix("# branch.head ") {
            if rest.trim() == "(detached)" {
                st.detached = true;
                st.branch.clear();
            } else {
                st.branch = rest.trim().to_string();
            }
        } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
            st.upstream = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for tok in rest.split_whitespace() {
                if let Some(n) = tok.strip_prefix('+') {
                    st.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = tok.strip_prefix('-') {
                    st.behind = n.parse().unwrap_or(0);
                }
            }
        } else if line.starts_with("1 ") {
            let cols: Vec<&str> = line.splitn(9, ' ').collect();
            if cols.len() == 9 {
                push_dirty(&mut st.dirty, cols[1], cols[8]);
            }
        } else if line.starts_with("2 ") {
            let cols: Vec<&str> = line.splitn(10, ' ').collect();
            if cols.len() == 10 {
                let path = cols[9].split('\t').next().unwrap_or(cols[9]);
                push_dirty(&mut st.dirty, cols[1], path);
            }
        } else if line.starts_with("u ") {
            let cols: Vec<&str> = line.splitn(11, ' ').collect();
            if cols.len() == 11 {
                push_dirty(&mut st.dirty, cols[1], cols[10]);
            }
        } else if let Some(path) = line.strip_prefix("? ") {
            push_dirty(&mut st.dirty, "??", path);
        }
    }
    st
}

/// All changed paths (tracked and untracked), in status order.
pub fn dirty_paths(st: &Status) -> Vec<String> {
    st.dirty.iter().map(|d| d.path.clone()).collect()
}

/// Unmerged paths in the worktree.
pub fn conflict_paths(st: &Status) -> Vec<String> {
    st.dirty.iter().filter(|d| d.conflict).map(|d| d.path.clone()).collect()
}

/// Local-first sync plan: upstream-changed paths that are clean locally are needed;
/// upstream-changed paths that are also locally modified are kept local first and become
/// conflict candidates. Order follows `upstream_changed`, deduplicated.
pub fn sync_plan(upstream_changed: &[String], local_dirty: &[String]) -> SyncPlan {
    let mut plan = SyncPlan { pull: !upstream_changed.is_empty(), ..Default::default() };
    for u in upstream_changed {
        if plan.needed.contains(u) || plan.conflicts.contains(u) {
            continue;
        }
        if local_dirty.iter().any(|d| d == u) {
            plan.conflicts.push(u.clone());
        } else {
            plan.needed.push(u.clone());
        }
    }
    plan
}

/// Decide what a sync should do from the current status and the divergence against the
/// fetched upstream (`ahead` local-only commits, `behind` upstream-only commits).
pub fn plan_sync(st: &Status, ahead: u32, behind: u32, upstream_changed: &[String]) -> SyncAction {
    if !st.operation.is_empty() {
        return SyncAction::Blocked(format!("a {} is in progress — finish or abort it first", st.operation));
    }
    let conflicts = conflict_paths(st);
    if !conflicts.is_empty() {
        return SyncAction::Blocked(format!("unresolved conflicts: {}", conflicts.join(", ")));
    }
    if st.detached {
        return SyncAction::Blocked("detached HEAD — check out the shared branch first".to_string());
    }
    if behind == 0 {
        return SyncAction::UpToDate;
    }
    let plan = sync_plan(upstream_changed, &dirty_paths(st));
    let stash = plan.conflicts;
    if ahead > 0 {
        SyncAction::Rebase { stash }
    } else {
        SyncAction::FastForward { stash }
    }
}

/// Classify a `git push` result. `msg` is stdout+stderr; the match is case-insensitive.
pub fn classify_push(code: i64, msg: &str) -> &'static str {
    if code == 0 {
        return "ok";
    }
    let m = msg.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| m.contains(n));
    if has(&[
        "non-fast-forward",
        "fetch first",
        "updates were rejected because the remote contains work",
        "tip of your current branch is behind",
        "cannot lock ref",
    ]) {
        return "non_fast_forward";
    }
    if has(&["pre-receive hook declined", "protected branch", "gh006", "remote rejected"]) {
        return "rejected";
    }
    if has(&[
        "authentication failed",
        "permission denied",
        "could not read username",
        "could not read from remote repository",
        "publickey",
        "terminal prompts disabled",
        " 403",
    ]) {
        return "auth";
    }
    "other"
}

/// Extract paths from git's `CONFLICT (...)` lines (merge, rebase, am, cherry-pick).
/// Covers `Merge conflict in <path>`, `CONFLICT (modify/delete): <path> deleted in ...`
/// and `CONFLICT (rename/rename): Rename ... in ...` (names the two sides' paths).
pub fn parse_conflict_lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some(idx) = line.find("CONFLICT (") else { continue };
        let rest = &line[idx..];
        let Some(close) = rest.find("): ") else { continue };
        let tail = rest[close + 3..].trim();
        let paths: Vec<String> = if let Some(p) = tail.strip_prefix("Merge conflict in ") {
            vec![p.trim().to_string()]
        } else if tail.starts_with("Rename ") {
            // Rename foo => bar (HEAD) ... — take the two bare names.
            let mut names: Vec<String> = Vec::new();
            let words: Vec<&str> = tail.split_whitespace().collect();
            let mut i = 0;
            while i + 3 < words.len() {
                if words[i] == "Rename" && words[i + 2] == "=>" {
                    names.push(words[i + 1].to_string());
                    names.push(words[i + 3].to_string());
                    break;
                }
                i += 1;
            }
            names
        } else {
            // "path deleted in ...", "path modified in ...", "path added in both", etc.
            tail.split_whitespace().next().map(|s| s.trim_end_matches(':').to_string()).into_iter().collect()
        };
        for p in paths.into_iter().filter(|p| !p.is_empty()) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# branch.oid 1111111111111111111111111111111111111111
# branch.head main
# branch.upstream origin/main
# branch.ab +2 -1
1 .M N... 100644 100644 100644 aaa bbb src/a.rs
1 M. N... 100644 100644 100644 aaa bbb docs/readme.md
2 R. N... 100644 100644 100644 aaa bbb R100 new name.txt\told name.txt
u UU N... 100644 100644 100644 100644 aaa bbb ccc src/conflict.rs
? notes.txt
! ignored.log
";

    #[test]
    fn parses_porcelain_v2_branch_dirty_and_conflicts() {
        let st = parse_status_v2(SAMPLE);
        assert_eq!(st.branch, "main");
        assert!(!st.detached);
        assert_eq!(st.head, "1111111111111111111111111111111111111111");
        assert_eq!(st.upstream, "origin/main");
        assert_eq!((st.ahead, st.behind), (2, 1));
        let paths = dirty_paths(&st);
        assert_eq!(paths, vec!["src/a.rs", "docs/readme.md", "new name.txt", "src/conflict.rs", "notes.txt"]);
        assert!(st.dirty[0].unstaged && !st.dirty[0].staged && !st.dirty[0].untracked);
        assert!(st.dirty[1].staged && !st.dirty[1].unstaged);
        assert!(st.dirty[3].conflict);
        assert!(st.dirty[4].untracked);
        assert_eq!(conflict_paths(&st), vec!["src/conflict.rs"]);
    }

    #[test]
    fn detached_and_unborn_heads_parse() {
        let st = parse_status_v2("# branch.oid (initial)\n# branch.head (detached)\n");
        assert!(st.detached);
        assert_eq!(st.branch, "");
        assert_eq!(st.head, "");
        let st = parse_status_v2("# branch.oid (initial)\n# branch.head main\n");
        assert!(!st.detached);
        assert_eq!(st.branch, "main");
        assert_eq!(st.head, "");
    }

    #[test]
    fn sync_plan_is_local_first() {
        let up = vec!["a.txt".to_string(), "b.txt".to_string(), "c.txt".to_string()];
        let dirty = vec!["b.txt".to_string(), "untracked.txt".to_string()];
        let p = sync_plan(&up, &dirty);
        assert!(p.pull);
        assert_eq!(p.needed, vec!["a.txt", "c.txt"]);
        assert_eq!(p.conflicts, vec!["b.txt"]);
        // A local edit to a file upstream did not touch stays local and is not a conflict.
        let p = sync_plan(&up, &["untracked.txt".to_string()]);
        assert_eq!(p.needed, vec!["a.txt", "b.txt", "c.txt"]);
        assert!(p.conflicts.is_empty());
        // Nothing upstream changed: nothing to pull.
        let p = sync_plan(&[], &dirty);
        assert!(!p.pull);
        assert!(p.needed.is_empty() && p.conflicts.is_empty());
        // Duplicates collapse.
        let p = sync_plan(&["a.txt".to_string(), "a.txt".to_string()], &[]);
        assert_eq!(p.needed, vec!["a.txt"]);
    }

    #[test]
    fn plan_sync_actions() {
        let mut st = Status { branch: "main".into(), ..Default::default() };
        let up = vec!["a.txt".to_string()];
        assert_eq!(plan_sync(&st, 0, 0, &up), SyncAction::UpToDate);
        assert_eq!(plan_sync(&st, 0, 2, &up), SyncAction::FastForward { stash: vec![] });
        assert_eq!(plan_sync(&st, 1, 2, &up), SyncAction::Rebase { stash: vec![] });

        // A local edit to a file upstream also changed is stashed, not overwritten.
        push_dirty(&mut st.dirty, " M", "a.txt");
        assert_eq!(plan_sync(&st, 0, 1, &up), SyncAction::FastForward { stash: vec!["a.txt".into()] });
        assert_eq!(plan_sync(&st, 3, 1, &up), SyncAction::Rebase { stash: vec!["a.txt".into()] });

        // A local edit upstream did not touch needs no stash: the fast-forward keeps it.
        let mut st = Status { branch: "main".into(), ..Default::default() };
        push_dirty(&mut st.dirty, " M", "local.txt");
        assert_eq!(plan_sync(&st, 0, 1, &up), SyncAction::FastForward { stash: vec![] });

        let mut blocked = Status { branch: "main".into(), operation: "rebase".into(), ..Default::default() };
        assert!(matches!(plan_sync(&blocked, 0, 1, &up), SyncAction::Blocked(_)));
        blocked.operation.clear();
        push_dirty(&mut blocked.dirty, "UU", "x.txt");
        assert!(matches!(plan_sync(&blocked, 0, 1, &up), SyncAction::Blocked(_)));
        let detached = Status { detached: true, ..Default::default() };
        assert!(matches!(plan_sync(&detached, 0, 1, &up), SyncAction::Blocked(_)));
    }

    #[test]
    fn push_classification() {
        assert_eq!(classify_push(0, ""), "ok");
        assert_eq!(
            classify_push(1, "! [rejected] HEAD -> main (non-fast-forward)\nerror: failed to push"),
            "non_fast_forward"
        );
        assert_eq!(classify_push(1, " ! [rejected] main -> main (fetch first)"), "non_fast_forward");
        assert_eq!(classify_push(1, "remote: error: GH006: Protected branch update failed"), "rejected");
        assert_eq!(classify_push(1, "fatal: Authentication failed for 'https://x'"), "auth");
        assert_eq!(classify_push(1, "fatal: Could not read from remote repository."), "auth");
        assert_eq!(classify_push(1, "fatal: something else"), "other");
    }

    #[test]
    fn conflict_lines_extract_paths() {
        let text = "\
Auto-merging src/a.rs
CONFLICT (content): Merge conflict in src/a.rs
CONFLICT (modify/delete): docs/old.md deleted in HEAD and modified in topic. Version topic left in tree.
CONFLICT (rename/rename): Rename old.txt => new.txt in HEAD.
";
        let p = parse_conflict_lines(text);
        assert_eq!(p, vec!["src/a.rs", "docs/old.md", "old.txt", "new.txt"]);
    }
}
