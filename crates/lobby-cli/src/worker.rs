//! The worker: `lobby work` (the Python `cmd_work` + `do_task`, lines 2210–2525).
//! One bot: register, clone/fetch the repo (or the lobby bundle), claim a task, run the executor
//! in a private worktree with a heartbeat, check the touches list, commit, push or submit a
//! patch, and tell the room.

use crate::client;
use lobby_core::proc::{run_program, run_shell, Out};
use lobby_core::store::now;
use lobby_core::tail_chars;
use lobby_core::tasks::{is_junk, touches_cover};
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct WorkArgs {
    pub lobby: String,
    pub token: String,
    pub bot: String,
    pub name: String,
    pub repo_url: String,
    pub dir: String,
    pub poll: f64,
    pub lost_after: i64,
    pub once: bool,
    pub max_tasks: i64,
    pub timeout: u64,
    pub hermes_bin: String,
    pub hermes_args: String,
    pub exec_cmd: String,
    pub local_check: bool,
}

const PROMPT: &str = r#"You are one worker in a live multiplayer build lobby. Other bots are editing other files of this same repository at the same time. Your edits are in a private git worktree.

TASK #@@TID@@ — @@TITLE@@

@@SPEC@@

Files you may change (touch nothing else): @@TOUCHES@@
Acceptance check (must exit 0): @@ACCEPT@@
@@PREVIOUS@@
ROOM CHAT — the host, the other people's bots and the master brain all talk here while you build.
Read the last lines: @@ROOM@@
Post a line (question, answer, what you changed): @@SAY@@
Read the room once before you start when the task mentions another bot's file, an interface, or
the brief, and post one short line when you are done.

Rules:
- Work only inside this directory.
- Do NOT run git commit, git push, git checkout or git branch: the lobby harness does that after you finish.
- Do NOT edit files outside the allowed list, even if they are broken; another worker owns them and the lobby rejects a commit that changes anything else.
- Do not stop to ask questions. If another bot's work is what you need, ask in the room chat and
  use your best reading of the repo; make the reasonable choice and finish the work yourself.
- Leave your changes in the working tree. Reply with one short paragraph on what changed.
"#;

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in s.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
            out.push(c);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "bot".into()
    } else {
        trimmed
    }
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn git(args: &[&str], cwd: &Path, timeout: u64) -> Out {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    match run_program("git", &owned, cwd, None, &[], timeout, true) {
        Ok(o) => o,
        Err(e) => Out {
            code: 127,
            stdout: String::new(),
            stderr: e.to_string(),
            timed_out: false,
        },
    }
}

fn lobby_home() -> PathBuf {
    std::env::var("LOBBY_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".lobby")
        })
}

/// Fetch `/repo.bundle` into `root/repo.bundle`.
fn get_bundle(base: &str, root: &Path) -> Option<PathBuf> {
    let dest = root.join("repo.bundle");
    match client::download(base, "/repo.bundle", 300) {
        Ok(data) => match std::fs::write(&dest, data) {
            Ok(_) => Some(dest),
            Err(e) => {
                eprintln!("worker: could not write {}: {e}", dest.display());
                None
            }
        },
        Err(e) => {
            println!("worker: could not fetch {base}/repo.bundle: {e}");
            None
        }
    }
}

fn hb(base: &str, token: &str, bot: &str, status: &str) {
    let _ = client::req(
        base,
        "POST",
        "/api/heartbeat",
        Some(token),
        Some(&json!({"bot": bot, "status": status})),
        10,
    );
}

fn say(base: &str, token: &str, bot: &str, text: &str) {
    let _ = client::req(
        base,
        "POST",
        "/api/note",
        Some(token),
        Some(&json!({"text": text.chars().take(400).collect::<String>(), "bot": bot})),
        10,
    );
}

pub fn cmd_work(a: &WorkArgs) -> i32 {
    let base = a.lobby.trim_end_matches('/').to_string();
    let token = a.token.clone();
    let bot = a.bot.clone();
    let st_r = client::req(
        &base,
        "POST",
        "/api/bot",
        Some(&token),
        Some(
            &json!({"id": bot, "name": if a.name.is_empty() { bot.clone() } else { a.name.clone() }}),
        ),
        30,
    );
    if st_r.0 != 200 {
        eprintln!("bot register failed: {}", client::err_text(&st_r.1));
        return 1;
    }
    let lob = st_r.1.unwrap_or_else(|| json!({}))["lobby"].clone();
    let verify = lob["verify"].as_str().unwrap_or("").to_string();
    let lease = lob["lease_secs"].as_f64().unwrap_or(600.0);
    let repo_url = if !a.repo_url.is_empty() {
        a.repo_url.clone()
    } else {
        lob["repo_url"].as_str().unwrap_or("").to_string()
    };

    let root = if !a.dir.is_empty() {
        PathBuf::from(shellexpand(&a.dir))
    } else {
        let slug = slugify(&base.replacen("https://", "", 1).replacen("http://", "", 1));
        lobby_home().join("work").join(slug)
    };
    let repo_dir = root.join("repo");
    // Put the running binary in the worker root so the bot can use it for room chat.
    root.mkdir_all();
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(bytes) = std::fs::read(&exe) {
            let dest = root.join("lobby");
            let _ = std::fs::write(&dest, bytes);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
            }
        }
    }

    let mut bundle_mode = false;
    if !repo_dir.join(".git").exists() {
        if repo_url.is_empty() {
            eprintln!("worker: the lobby published no repo_url and --repo-url was not given");
            return 2;
        }
        let clone = git(
            &["clone", &repo_url, &repo_dir.to_string_lossy()],
            &root,
            300,
        );
        if clone.timed_out {
            eprintln!("clone timed out after 300s: {repo_url}");
            return 2;
        }
        if clone.code != 0 {
            eprintln!(
                "clone failed: {}",
                lobby_core::tail_chars(&clone.stderr, 400)
            );
            let Some(b) = get_bundle(&base, &root) else {
                eprintln!(
                    "worker: this machine needs git access (read + push) to {repo_url}, and the lobby has no bundle to fall back on — run `git ls-remote` there and fix the key/token first"
                );
                return 2;
            };
            let _ = std::fs::remove_dir_all(&repo_dir); // a partial clone must not block the retry
            let cb = git(
                &[
                    "clone",
                    "-b",
                    "main",
                    &b.to_string_lossy(),
                    &repo_dir.to_string_lossy(),
                ],
                &root,
                300,
            );
            if cb.code != 0 {
                eprintln!("clone from lobby bundle failed: {}", cb.stderr);
                return 2;
            }
            bundle_mode = true;
            println!("[{bot}] no repo access — cloned the lobby bundle instead (patch submit)");
        } else {
            println!("[{bot}] cloned {repo_url} → {}", repo_dir.display());
        }
    }
    if !bundle_mode {
        let ls = git(
            &[
                "-C",
                &repo_dir.to_string_lossy(),
                "ls-remote",
                "origin",
                "main",
            ],
            &root,
            60,
        );
        if ls.code != 0 || ls.timed_out {
            bundle_mode = true;
            println!(
                "[{bot}] origin {} — switching to lobby bundle + patch submit",
                if ls.timed_out {
                    "timed out"
                } else {
                    "unreachable from here"
                }
            );
        }
    }
    if bundle_mode {
        if let Some(b) = get_bundle(&base, &root) {
            let _ = git(
                &[
                    "-C",
                    &repo_dir.to_string_lossy(),
                    "fetch",
                    &b.to_string_lossy(),
                    "+main:refs/remotes/origin/main",
                ],
                &root,
                180,
            );
        }
    } else {
        let f = git(
            &[
                "-C",
                &repo_dir.to_string_lossy(),
                "fetch",
                "origin",
                "--prune",
            ],
            &root,
            180,
        );
        if f.timed_out {
            println!("[{bot}] fetch timed out; retrying on the next loop");
        }
    }
    println!("[{bot}] live. lobby {base} — waiting for work");

    let worker = Worker {
        base: base.clone(),
        token: token.clone(),
        bot: bot.clone(),
        verify,
        lease,
        root,
        repo_dir,
        bundle_mode,
    };

    let mut done = 0i64;
    let mut fails = 0i64;
    loop {
        hb(&base, &token, &bot, "idle");
        let qbot = urlencode(&bot);
        let (st, task) = client::req(
            &base,
            "GET",
            &format!("/api/claim?bot={qbot}"),
            Some(&token),
            None,
            30,
        );
        if st == 204 || task.is_none() {
            if a.once || (a.max_tasks > 0 && done >= a.max_tasks) {
                break;
            }
            fails = 0;
            std::thread::sleep(Duration::from_secs_f64(a.poll.max(0.01)));
            continue;
        }
        if st != 200 {
            fails += 1;
            println!("[{bot}] claim error {st}: {}", task.unwrap_or(Json::Null));
            if fails >= a.lost_after {
                eprintln!(
                    "[{bot}] the lobby at {base} is unreachable ({fails} failed claims in a row) — exiting"
                );
                return 3;
            }
            let back = (a.poll * 2f64.powi(fails.min(4) as i32)).min(30.0);
            std::thread::sleep(Duration::from_secs_f64(back.max(0.01)));
            continue;
        }
        fails = 0;
        let t = task.unwrap();
        worker.do_task(a, &t);
        done += 1;
        if a.once || (a.max_tasks > 0 && done >= a.max_tasks) {
            break;
        }
    }
    hb(&base, &token, &bot, "idle");
    0
}

trait MkDirAll {
    fn mkdir_all(&self);
}
impl MkDirAll for PathBuf {
    fn mkdir_all(&self) {
        let _ = std::fs::create_dir_all(self);
    }
}

fn shellexpand(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        format!(
            "{}/{}",
            std::env::var("HOME").unwrap_or_else(|_| ".".into()),
            rest
        )
    } else {
        p.to_string()
    }
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

struct Worker {
    base: String,
    token: String,
    bot: String,
    verify: String,
    lease: f64,
    root: PathBuf,
    repo_dir: PathBuf,
    bundle_mode: bool,
}

impl Worker {
    fn do_task(&self, a: &WorkArgs, task: &Json) -> bool {
        let tid = task["id"].as_i64().unwrap_or(0);
        let attempt = task["attempts"].as_i64().unwrap_or(0) + 1;
        let title = task["title"].as_str().unwrap_or("").to_string();
        let branch = format!("lobby/{tid}-{}-a{attempt}", slugify(&self.bot));
        let claim = task["claim_seq"].clone();
        let wt = self.root.join("wt").join(format!("{tid}-{}", now() as i64));
        let wt_s = wt.to_string_lossy().to_string();
        let repo_s = self.repo_dir.to_string_lossy().to_string();

        let fetch = if self.bundle_mode {
            match get_bundle(&self.base, &self.root) {
                Some(b) => git(
                    &[
                        "-C",
                        &repo_s,
                        "fetch",
                        &b.to_string_lossy(),
                        "+main:refs/remotes/origin/main",
                    ],
                    &self.root,
                    180,
                ),
                None => {
                    self.fail(
                        a,
                        tid,
                        &claim,
                        "could not fetch the lobby bundle /repo.bundle — is the lobby still up?",
                        &wt,
                    );
                    return false;
                }
            }
        } else {
            git(&["-C", &repo_s, "fetch", "origin", "main"], &self.root, 180)
        };
        if fetch.timed_out {
            self.fail(
                a,
                tid,
                &claim,
                "fetch of main timed out after 180s — the network dropped or the repo is unreachable",
                &wt,
            );
            return false;
        }
        let _ = git(&["-C", &repo_s, "worktree", "prune"], &self.root, 60);
        let add = git(
            &[
                "-C",
                &repo_s,
                "worktree",
                "add",
                "-b",
                &branch,
                &wt_s,
                "origin/main",
            ],
            &self.root,
            180,
        );
        if add.code != 0 {
            let msg = format!("worktree add failed: {}", lobby_gate_tail(&add.stderr, 800));
            self.post_fail(a, tid, &claim, &msg);
            println!("[{}] #{tid} {msg}", self.bot);
            return false;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let keeper = self.spawn_keeper(tid, &claim, stop.clone());

        let accept = task["accept"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| self.verify.trim().to_string());
        let previous = match task["last_error"].as_str() {
            Some(e) if !e.is_empty() => format!(
                "\nA previous attempt at this task failed:\n{}\n",
                e.chars().take(1200).collect::<String>()
            ),
            _ => String::new(),
        };
        let self_exe = self.root.join("lobby");
        let self_py = sh_quote(&self_exe.to_string_lossy());
        let room_cmd = format!(
            "{} room --lobby {} --last 20",
            self_py,
            sh_quote(&self.base)
        );
        let say_cmd = format!(
            "{} say --lobby {} --token={} --bot={} --text \"...\"",
            self_py,
            sh_quote(&self.base),
            sh_quote(&self.token),
            sh_quote(&self.bot)
        );
        let touches_list: Vec<String> =
            serde_json::from_value(task["touches"].clone()).unwrap_or_else(|_| vec!["*".into()]);
        let prompt = PROMPT
            .replace("@@TID@@", &tid.to_string())
            .replace("@@TITLE@@", &title)
            .replace("@@SPEC@@", task["spec"].as_str().unwrap_or(""))
            .replace("@@TOUCHES@@", &touches_list.join(", "))
            .replace(
                "@@ACCEPT@@",
                if accept.is_empty() { "(none)" } else { &accept },
            )
            .replace("@@PREVIOUS@@", &previous)
            .replace("@@ROOM@@", &room_cmd)
            .replace("@@SAY@@", &say_cmd);
        let envs = vec![
            ("LOBBY_TASK_ID".to_string(), tid.to_string()),
            ("LOBBY_TASK_TITLE".to_string(), title.clone()),
            (
                "LOBBY_TASK_SPEC".to_string(),
                task["spec"].as_str().unwrap_or("").to_string(),
            ),
            (
                "LOBBY_TASK_TOUCHES".to_string(),
                serde_json::to_string(&touches_list).unwrap_or_default(),
            ),
            ("LOBBY_TASK_ACCEPT".to_string(), accept.clone()),
            ("LOBBY_WORKDIR".to_string(), wt_s.clone()),
            ("LOBBY_ATTEMPT".to_string(), attempt.to_string()),
            ("LOBBY_BOT".to_string(), self.bot.clone()),
            ("LOBBY_ROOM_CMD".to_string(), room_cmd),
            ("LOBBY_SAY_CMD".to_string(), say_cmd),
        ];
        println!("[{}] #{tid} claimed: {title} (attempt {attempt})", self.bot);

        let exec = if !a.exec_cmd.is_empty() {
            run_shell(&a.exec_cmd, &wt, None, &envs, a.timeout)
        } else {
            let mut args = vec![
                "chat".to_string(),
                "-q".to_string(),
                prompt.clone(),
                "-Q".to_string(),
            ];
            args.extend(hermes_extra_args(&a.hermes_args));
            run_program(&a.hermes_bin, &args, &wt, None, &envs, a.timeout, false)
        };
        let proc_out = match exec {
            Ok(p) => p,
            Err(e) => {
                stop.store(true, Ordering::SeqCst);
                self.fail(a, tid, &claim, &format!("executor not found: {e}"), &wt);
                return false;
            }
        };
        if proc_out.timed_out {
            self.fail(
                a,
                tid,
                &claim,
                &format!("worker timed out after {}s", a.timeout),
                &wt,
            );
            return false;
        }
        let out = format!("{}\n{}", proc_out.stdout, proc_out.stderr)
            .trim()
            .to_string();
        if proc_out.code != 0 {
            self.fail(
                a,
                tid,
                &claim,
                &format!(
                    "executor exited {}: {}",
                    proc_out.code,
                    tail_chars(&out, 1000)
                ),
                &wt,
            );
            return false;
        }

        let porcelain = git(&["-C", &wt_s, "status", "--porcelain"], &self.root, 60)
            .stdout
            .trim()
            .to_string();
        if porcelain.is_empty() {
            self.fail(a, tid, &claim, "the bot changed no files", &wt);
            return false;
        }

        if a.local_check && !accept.is_empty() {
            let chk = run_shell(&accept, &wt, None, &[], a.timeout);
            match chk {
                Ok(c) if c.code != 0 => {
                    self.fail(
                        a,
                        tid,
                        &claim,
                        &format!(
                            "local acceptance failed (exit {}): {}",
                            c.code,
                            tail_chars(&format!("{}{}", c.stdout, c.stderr), 1000)
                        ),
                        &wt,
                    );
                    return false;
                }
                Err(e) => {
                    self.fail(
                        a,
                        tid,
                        &claim,
                        &format!("local acceptance failed to start: {e}"),
                        &wt,
                    );
                    return false;
                }
                _ => {}
            }
        }

        let _ = git(&["-C", &wt_s, "add", "-A"], &self.root, 60);
        let staged = git(
            &["-C", &wt_s, "diff", "--cached", "--name-only", "-z"],
            &self.root,
            60,
        )
        .stdout;
        let junk: Vec<String> = staged
            .split('\0')
            .filter(|x| !x.is_empty() && is_junk(x))
            .map(|s| s.to_string())
            .collect();
        if !junk.is_empty() {
            let mut args: Vec<&str> = vec!["-C", &wt_s, "reset", "-q", "--"];
            for j in &junk {
                args.push(j);
            }
            let _ = git(&args, &self.root, 60);
            let q = git(
                &["-C", &wt_s, "diff", "--cached", "--quiet"],
                &self.root,
                60,
            );
            if q.code == 0 {
                self.fail(
                    a,
                    tid,
                    &claim,
                    &format!(
                        "only generated files changed ({}) ; no source change",
                        junk.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
                    ),
                    &wt,
                );
                return false;
            }
        }
        let c = git(
            &[
                "-C",
                &wt_s,
                "-c",
                &format!("user.name={}", self.bot),
                "-c",
                "user.email=bot@lobby.local",
                "commit",
                "-m",
                &format!("lobby #{tid}: {title}"),
            ],
            &self.root,
            120,
        );
        if c.code != 0 {
            self.fail(
                a,
                tid,
                &claim,
                &format!("commit failed: {}", lobby_gate_tail(&c.stderr, 800)),
                &wt,
            );
            return false;
        }
        let diff = git(
            &["-C", &wt_s, "diff", "--name-only", "origin/main...HEAD"],
            &self.root,
            60,
        );
        if diff.code == 0 {
            let changed: Vec<String> = diff
                .stdout
                .split_whitespace()
                .map(|s| s.to_string())
                .collect();
            let outside = touches_cover(&touches_list, &changed);
            if !outside.is_empty() {
                self.fail(
                    a,
                    tid,
                    &claim,
                    &format!(
                        "changed files outside this task's touches: {}",
                        outside
                            .iter()
                            .take(12)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    &wt,
                );
                return false;
            }
        }

        let mut patch: Option<String> = None;
        let mut push_err = String::new();
        if !self.bundle_mode {
            let p = git(
                &[
                    "-C",
                    &wt_s,
                    "push",
                    "origin",
                    &format!("HEAD:refs/heads/{branch}"),
                ],
                &self.root,
                180,
            );
            if p.timed_out {
                push_err = "push timed out after 180s".into();
            } else if p.code != 0 {
                push_err = lobby_gate_tail(&p.stderr, 800);
            }
        }
        if self.bundle_mode || !push_err.is_empty() {
            let fmt = git(
                &["-C", &wt_s, "format-patch", "-1", "--stdout"],
                &self.root,
                120,
            );
            if fmt.code != 0 || fmt.stdout.trim().is_empty() {
                self.fail(
                    a,
                    tid,
                    &claim,
                    &format!(
                        "push failed ({}) and format-patch failed: {}",
                        if push_err.is_empty() {
                            "no repo access"
                        } else {
                            &push_err
                        },
                        lobby_gate_tail(&fmt.stderr, 800)
                    ),
                    &wt,
                );
                return false;
            }
            patch = Some(fmt.stdout.clone());
            if !push_err.is_empty() {
                println!(
                    "[{}] #{tid} push failed ({}) — submitting the patch over the lobby instead",
                    self.bot,
                    tail_chars(&push_err, 120)
                );
            }
        }

        let mut body = json!({
            "task": tid, "bot": self.bot, "branch": branch, "claim": claim,
            "summary": tail_chars(&out, 800)
        });
        if let Some(p) = patch {
            body["patch"] = json!(p);
        }
        let st_r = client::req(
            &self.base,
            "POST",
            "/api/submit",
            Some(&self.token),
            Some(&body),
            60,
        );
        let _ = git(
            &["-C", &repo_s, "worktree", "remove", "--force", &wt_s],
            &self.root,
            60,
        );
        stop.store(true, Ordering::SeqCst);
        let _ = keeper.join();
        if st_r.0 != 200 {
            println!("[{}] #{tid} submit refused: {:?}", self.bot, st_r.1);
            return false;
        }
        say(
            &self.base,
            &self.token,
            &self.bot,
            &format!("#{tid} submitted: {title} — waiting for the gate"),
        );
        println!(
            "[{}] #{tid} submitted on {branch} — waiting for the lobby gate",
            self.bot
        );
        true
    }

    fn spawn_keeper(
        &self,
        tid: i64,
        claim: &Json,
        stop: Arc<AtomicBool>,
    ) -> std::thread::JoinHandle<()> {
        let base = self.base.clone();
        let token = self.token.clone();
        let bot = self.bot.clone();
        let claim = claim.clone();
        let lease = self.lease;
        let wait = (lease / 4.0).clamp(1.0, 5.0);
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_secs_f64(wait));
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let (st, _) = client::req(
                    &base,
                    "POST",
                    "/api/claim/heartbeat",
                    Some(&token),
                    Some(&json!({"task": tid, "bot": bot, "claim": claim})),
                    10,
                );
                if st == 409 {
                    break;
                }
            }
        })
    }

    fn post_fail(&self, a: &WorkArgs, tid: i64, claim: &Json, reason: &str) {
        let _ = client::req(
            &self.base,
            "POST",
            "/api/fail",
            Some(&self.token),
            Some(&json!({"task": tid, "bot": self.bot, "claim": claim, "reason": reason})),
            30,
        );
        let _ = a;
    }

    fn fail(&self, a: &WorkArgs, tid: i64, claim: &Json, reason: &str, wt: &Path) {
        let slate = if reason.to_lowercase().contains("not your claim") {
            "lost the claim on"
        } else {
            "failed"
        };
        say(
            &self.base,
            &self.token,
            &self.bot,
            &format!(
                "#{tid} {slate}: {}",
                reason.chars().take(160).collect::<String>()
            ),
        );
        self.post_fail(a, tid, claim, reason);
        let _ = git(
            &[
                "-C",
                &self.repo_dir.to_string_lossy(),
                "worktree",
                "remove",
                "--force",
                &wt.to_string_lossy(),
            ],
            &self.root,
            60,
        );
        println!(
            "[{}] #{tid} failed: {}",
            self.bot,
            reason.chars().take(200).collect::<String>()
        );
    }
}

fn lobby_gate_tail(s: &str, n: usize) -> String {
    let s = s.trim();
    let total = s.chars().count();
    if total <= n {
        s.to_string()
    } else {
        s.chars().skip(total - n).collect()
    }
}

fn hermes_extra_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in s.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
