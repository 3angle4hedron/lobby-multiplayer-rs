//! `lobby` — the single binary CLI + server + worker, ported from `lobby.py`
//! (`build_parser`, lines 2526–2677, and the `cmd_*` functions 1853–2208).

mod client;
mod gitcmd;
mod group;
mod worker;

use base64::Engine;
use clap::{Args, Parser, Subcommand};
use lobby_core::store::{now, random_hex};
use lobby_core::{profile, App, Config};
use lobby_gate::{git, verify_main};
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Parser)]
#[command(name = "lobby", version, about = "multiplayer build lobby for Hermes bots")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// host a lobby (server + integrator)
    Up(UpArgs),
    /// create a member and print the worker command
    Join(JoinArgs),
    /// add a task to the pool
    Task(TaskArgs),
    /// ask the host's Hermes to split the goal into tasks
    Plan(GoalArgs),
    /// make a multi-use invite code + link
    Invite(InviteArgs),
    /// add text, a link or an image to the host's brief
    Brief(BriefArgs),
    /// send an idea to the master brain for a verdict
    Idea(IdeaArgs),
    /// resume auto mode after done / paused / stalled
    AutoResume(AutoResumeArgs),
    /// run one master-brain pass now
    Brain(BrainArgs),
    /// post a note to the lobby feed
    Note(NoteArgs),
    /// room chat as yourself or as a bot (--bot)
    Say(SayArgs),
    /// print the last room chat lines
    Room(RoomArgs),
    /// put a blocked task back in the pool
    Requeue(RequeueArgs),
    /// print the board
    Status(StatusArgs),
    /// show the planner / master brain / auto mode toggles
    Toggles(TogglesArgs),
    /// switch a toggle: `lobby toggle planner|brain|auto on|off`
    Toggle(ToggleArgs),
    /// run one Hermes bot in the lobby
    Work(WorkCliArgs),
    /// ask a group of Hermes profiles one question (auto-selected, effort-scaled, peer asks)
    Group(GroupCliArgs),
    /// git awareness for the shared repo: status, local-first sync
    Git(GitCliArgs),
}

#[derive(Args)]
struct GitCliArgs {
    #[command(subcommand)]
    cmd: GitCmd,
}

#[derive(Subcommand)]
enum GitCmd {
    /// show branch, tracking, ahead/behind, dirty files and conflicts
    Status(GitStatusCli),
    /// local-first pull: fetch, keep local edits, fast-forward or rebase, name conflicts
    Sync(GitSyncCli),
}

#[derive(Args)]
struct GitStatusCli {
    /// git working tree (default: current directory)
    #[arg(long, default_value = ".")]
    repo: String,
    /// print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct GitSyncCli {
    /// git working tree (default: current directory)
    #[arg(long, default_value = ".")]
    repo: String,
    /// remote to fetch the shared branch from
    #[arg(long, default_value = "origin")]
    remote: String,
    /// branch to sync (default: current branch)
    #[arg(long, default_value = "")]
    branch: String,
    /// print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct GroupCliArgs {
    #[command(subcommand)]
    cmd: GroupCmd,
}

#[derive(Subcommand)]
enum GroupCmd {
    /// ask the group: auto-select profiles, scale effort by users, route ASK lines, chair synthesis
    Ask(GroupAskArgs),
}

#[derive(Args)]
struct GroupAskArgs {
    /// the question for the group
    #[arg(long)]
    question: String,
    /// comma separated profile names, or 'all' (default: auto-select by relevance)
    #[arg(long, default_value = "")]
    profiles: String,
    /// people/agents active in the group; scales how many profiles and how much effort
    #[arg(long, default_value_t = 1)]
    users: u32,
    /// cap the number of selected profiles (0 = no cap)
    #[arg(long, default_value_t = 0)]
    max_profiles: usize,
    /// effort level; auto scales from --users and question complexity
    #[arg(long, value_enum, default_value_t = group::EffortFlag::Auto)]
    effort: group::EffortFlag,
    /// agent CLI to invoke for each profile
    #[arg(long, default_value = "hermes")]
    hermes: String,
    /// seconds allowed for one profile call
    #[arg(long, default_value_t = 300)]
    timeout: u64,
    /// print the plan and make no calls
    #[arg(long)]
    dry_run: bool,
    /// skip the default-profile master-brain synthesis
    #[arg(long)]
    no_chair: bool,
    /// print the machine-readable result as JSON
    #[arg(long)]
    json: bool,
    /// loop rounds until the chair verdict is DONE or a cap is hit
    #[arg(long)]
    until_done: bool,
    /// acceptance criteria for the until-done loop; implies --until-done
    #[arg(long, default_value = "")]
    done: String,
    /// maximum rounds when --until-done is on
    #[arg(long, default_value_t = group::DEFAULT_MAX_ROUNDS)]
    max_rounds: usize,
    /// estimated token cap across all prompts and answers (0 = no cap)
    #[arg(long, default_value_t = 0)]
    budget_tokens: u64,
    /// cap the compact shared brief in characters
    #[arg(long, default_value_t = group::DEFAULT_DIGEST_CHARS)]
    digest_chars: usize,
    /// fast mode: at most 3 profiles, effort capped at medium, 1 round unless --until-done
    #[arg(long)]
    fast: bool,
    /// overall time cap for the whole group run, in seconds
    #[arg(long, default_value_t = group::DEFAULT_MAX_SECONDS)]
    max_seconds: u64,
}

#[derive(Args, Clone)]
struct LobbyToken {
    #[arg(long)]
    lobby: String,
    #[arg(long)]
    token: String,
}

#[derive(Args)]
struct UpArgs {
    /// your clean git checkout; merges land here
    #[arg(long)]
    repo: String,
    /// git URL workers clone (default: origin)
    #[arg(long, default_value = "")]
    repo_url: String,
    #[arg(long, default_value = "")]
    goal: String,
    /// default accept command, run on every branch before merge
    #[arg(long, default_value = "")]
    verify: String,
    /// the gate runs only --verify; a task's own accept never executes on the host
    #[arg(long)]
    gate_verify_only: bool,
    #[arg(long, default_value_t = 300)]
    verify_timeout: u64,
    #[arg(long, default_value = "lobby")]
    name: String,
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// URL to print instead of the guessed LAN address
    #[arg(long, default_value = "")]
    advertise: String,
    #[arg(long, default_value_t = 8787)]
    port: u16,
    #[arg(long, default_value_t = 600.0)]
    lease: f64,
    #[arg(long, default_value_t = 3)]
    max_attempts: i64,
    #[arg(long)]
    state: Option<String>,
    /// brief / invite / plan / brain need the host token and the gate runs only --verify
    #[arg(long)]
    host_writes_only: bool,
    #[arg(long, default_value = "hermes")]
    planner_bin: String,
    /// test hook: shell command (prompt on stdin)
    #[arg(long, default_value = "")]
    planner_cmd: String,
    #[arg(long, default_value_t = 600)]
    plan_timeout: u64,
    /// legacy flag kept for compatibility: the master brain loop is on by default
    #[arg(long, conflicts_with = "no_brain")]
    brain: bool,
    /// test hook: brain command (prompt on stdin, JSON out)
    #[arg(long, default_value = "")]
    brain_cmd: String,
    #[arg(long, default_value = "hermes")]
    brain_bin: String,
    /// Hermes profile for the planner and master brain (`hermes -p NAME ...`); LOBBY_PROFILE fallback
    #[arg(long, default_value = "")]
    profile: String,
    #[arg(long, default_value_t = 20.0)]
    brain_interval: f64,
    /// legacy flag kept for compatibility: auto mode is on by default
    #[arg(long, conflicts_with = "no_auto")]
    auto: bool,
    /// start with the planner disabled (it is on by default; toggle at runtime with `lobby toggle planner on`)
    #[arg(long)]
    no_planner: bool,
    /// start with the master brain disabled (it is on by default; toggle with `lobby toggle brain on`)
    #[arg(long)]
    no_brain: bool,
    /// start with auto mode disabled (it is on by default; toggle with `lobby toggle auto on`)
    #[arg(long)]
    no_auto: bool,
    /// extra auto passes bought by each resume (default 1; rounds_used is cumulative)
    #[arg(long, default_value_t = 1)]
    auto_resume_rounds: i64,
    /// max auto-fed brain passes per lobby before auto pauses (default 8)
    #[arg(long, default_value_t = 8)]
    auto_rounds: i64,
}

#[derive(Args)]
struct JoinArgs {
    /// invite link (hub URL + token, or /i/CODE) — prints the worker command
    #[arg(value_name = "INVITE")]
    invite: Option<String>,
    /// lobby base URL (alternative to the invite link)
    #[arg(long, default_value = "")]
    lobby: String,
    #[arg(long, default_value = "")]
    name: String,
}

#[derive(Args)]
struct TaskArgs {
    #[command(flatten)]
    lt: LobbyToken,
    #[arg(long)]
    title: String,
    /// spec text, or '-' to read stdin
    #[arg(long, default_value = "")]
    spec: String,
    #[arg(long, default_value = "")]
    spec_file: String,
    /// comma separated files/dirs this task may write
    #[arg(long, default_value = "")]
    touches: String,
    /// command that must exit 0 (defaults to lobby verify)
    #[arg(long, default_value = "")]
    accept: String,
    /// comma separated task ids that must be merged first
    #[arg(long, default_value = "")]
    deps: String,
    #[arg(long, default_value_t = 0)]
    priority: i64,
}

#[derive(Args)]
struct GoalArgs {
    #[command(flatten)]
    lt: LobbyToken,
    /// override the lobby goal
    #[arg(long, default_value = "")]
    goal: String,
    /// Hermes profile for this plan pass; LOBBY_PROFILE fallback
    #[arg(long, default_value = "")]
    profile: String,
}

#[derive(Args)]
struct InviteArgs {
    #[command(flatten)]
    lt: LobbyToken,
    #[arg(long, default_value = "")]
    note: String,
}

#[derive(Args)]
struct BriefArgs {
    #[command(flatten)]
    lt: LobbyToken,
    /// text, or '-' for stdin
    #[arg(long, default_value = "")]
    text: String,
    /// mark the text as a link
    #[arg(long)]
    link: bool,
    /// path to an image file to attach
    #[arg(long, default_value = "")]
    image: String,
}

#[derive(Args)]
struct IdeaArgs {
    #[command(flatten)]
    lt: LobbyToken,
    /// idea text, or '-' for stdin
    #[arg(long, default_value = "")]
    text: String,
}

#[derive(Args)]
struct AutoResumeArgs {
    #[command(flatten)]
    lt: LobbyToken,
}

#[derive(Args)]
struct TogglesArgs {
    #[arg(long)]
    lobby: String,
}

#[derive(Args)]
struct ToggleArgs {
    #[command(flatten)]
    lt: LobbyToken,
    /// planner, brain or auto
    name: String,
    /// on or off
    state: String,
}

#[derive(Args)]
struct BrainArgs {
    #[command(flatten)]
    lt: LobbyToken,
    /// Hermes profile for this brain pass; LOBBY_PROFILE fallback
    #[arg(long, default_value = "")]
    profile: String,
}

#[derive(Args)]
struct NoteArgs {
    #[command(flatten)]
    lt: LobbyToken,
    #[arg(long)]
    text: String,
}

#[derive(Args)]
struct SayArgs {
    #[command(flatten)]
    lt: LobbyToken,
    /// message, or '-' for stdin
    #[arg(long)]
    text: String,
    /// show the line under this bot name
    #[arg(long, default_value = "")]
    bot: String,
}

#[derive(Args)]
struct RoomArgs {
    #[arg(long)]
    lobby: String,
    #[arg(long, default_value_t = 20)]
    last: i64,
}

#[derive(Args)]
struct RequeueArgs {
    #[command(flatten)]
    lt: LobbyToken,
    #[arg(long)]
    task: i64,
}

#[derive(Args)]
struct StatusArgs {
    #[arg(long)]
    lobby: String,
}

#[derive(Args)]
struct WorkCliArgs {
    #[arg(long)]
    lobby: String,
    #[arg(long)]
    token: String,
    #[arg(long)]
    bot: String,
    /// display name (default: bot id)
    #[arg(long, default_value = "")]
    name: String,
    #[arg(long, default_value = "")]
    repo_url: String,
    /// worker checkout dir (default `~/.lobby/work/<lobby>`)
    #[arg(long, default_value = "")]
    dir: String,
    #[arg(long, default_value_t = 2.0)]
    poll: f64,
    /// exit (code 3) after this many failed claims in a row — the lobby is gone
    #[arg(long, default_value_t = 5)]
    lost_after: i64,
    /// claim at most one task then exit
    #[arg(long)]
    once: bool,
    #[arg(long, default_value_t = 0)]
    max_tasks: i64,
    /// seconds allowed for one task turn
    #[arg(long, default_value_t = 900)]
    timeout: u64,
    #[arg(long, default_value = "hermes")]
    hermes_bin: String,
    /// extra args for `hermes chat -q ...`
    #[arg(long, default_value = "")]
    hermes_args: String,
    /// Hermes profile for this worker (`hermes -p NAME ...`); LOBBY_PROFILE fallback
    #[arg(long, default_value = "")]
    profile: String,
    /// test hook: shell command instead of hermes
    #[arg(long = "exec", default_value = "")]
    exec_cmd: String,
    #[arg(long = "no-local-check")]
    no_local_check: bool,
}

fn read_stdin() -> String {
    use std::io::Read;
    let mut s = String::new();
    let _ = std::io::stdin().read_to_string(&mut s);
    s
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut last = false;
    for c in s.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
            out.push(c);
            last = false;
        } else if !last {
            out.push('-');
            last = true;
        }
    }
    let t = out.trim_matches('-').to_string();
    if t.is_empty() {
        "bot".into()
    } else {
        t
    }
}

fn chmod(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
}

/// Resolve `--profile` with the `LOBBY_PROFILE` fallback and reject names that could be read
/// as a Hermes flag or contain a path separator.
fn checked_profile(raw: &str) -> Result<String, i32> {
    let p = profile::resolve(raw);
    if !p.is_empty() && !profile::valid_name(&p) {
        eprintln!("lobby: invalid profile name {p:?} — use letters, digits, '-', '_' or '.' (no leading '-')");
        return Err(2);
    }
    Ok(p)
}

fn cmd_up(a: UpArgs) -> i32 {
    let profile = match checked_profile(&a.profile) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let verify = a.verify.trim().to_string();
    if (a.gate_verify_only || a.host_writes_only) && verify.is_empty() {
        eprintln!(
            "lobby: --gate-verify-only / --host-writes-only run only --verify at the gate (a member's task accept command is shell on this host); pass --verify <command>"
        );
        return 2;
    }
    if a.auto && verify.is_empty() {
        eprintln!(
            "lobby: --auto needs --verify — a 'done' verdict is only accepted when --verify passes on main, so without one auto mode has no proof to stop on (or start with --no-auto)"
        );
        return 2;
    }
    let repo = match std::fs::canonicalize(shellexpand(&a.repo)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("lobby: {}: {e}", a.repo);
            return 2;
        }
    };
    if !repo.join(".git").exists() {
        eprintln!("lobby: {} is not a git working tree (--repo must be your checkout)", repo.display());
        return 2;
    }
    let dirty = git(&["-C", &repo.to_string_lossy(), "status", "--porcelain"], &repo);
    let dirty_s = dirty.stdout.trim().to_string();
    if !dirty_s.is_empty() {
        eprintln!("lobby: server checkout has uncommitted changes; commit/stash them so main stays clean");
        eprintln!("{}", dirty_s.chars().take(600).collect::<String>());
        return 2;
    }
    let mut url = a.repo_url.clone();
    if url.is_empty() {
        let r = git(&["-C", &repo.to_string_lossy(), "remote", "get-url", "origin"], &repo);
        if r.code == 0 {
            url = r.stdout.trim().to_string();
        }
    }
    if url.is_empty() {
        eprintln!("lobby: no origin remote and no --repo-url; workers would have nothing to clone");
        return 2;
    }
    {
        let st = lobby_gate::status_of(&repo);
        let short: String = st.head.chars().take(7).collect();
        let track = if st.upstream.is_empty() {
            "no upstream".to_string()
        } else {
            format!("{} +{}/-{}", st.upstream, st.ahead, st.behind)
        };
        println!(
            "[lobby] git: {} @ {} — {track}",
            if st.detached { "detached HEAD" } else { st.branch.as_str() },
            if short.is_empty() { "(unborn)" } else { short.as_str() }
        );
        if st.behind > 0 {
            println!(
                "[lobby] WARNING: this checkout is {} commit(s) behind {} — the gate pushes on top of local main; `lobby git sync --repo {}` first",
                st.behind,
                st.upstream,
                repo.display()
            );
        }
    }
    let state = PathBuf::from(shellexpand(&a.state.clone().unwrap_or_else(|| {
        let home = std::env::var("LOBBY_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".lobby"));
        home.join("server").to_string_lossy().to_string()
    })));
    if let Err(e) = std::fs::create_dir_all(&state) {
        eprintln!("lobby: could not create state dir {}: {e}", state.display());
        return 2;
    }
    let state = std::fs::canonicalize(&state).unwrap_or(state);
    chmod(&state, 0o700);

    let planner_enabled = !a.no_planner;
    let brain_enabled = a.brain || !a.no_brain;
    let auto_mode = a.auto || !a.no_auto;
    let cfg = Config {
        name: a.name.clone(),
        goal: a.goal.clone(),
        repo: repo.clone(),
        repo_url: url.clone(),
        verify: verify.clone(),
        verify_timeout: a.verify_timeout,
        lease: a.lease,
        max_attempts: a.max_attempts,
        gate_verify_only: a.gate_verify_only || a.host_writes_only,
        host_token: String::new(),
        host_writes_only: a.host_writes_only,
        max_body: 12 * 1024 * 1024,
        state_dir: state.clone(),
        planner_enabled,
        planner_bin: a.planner_bin.clone(),
        planner_cmd: a.planner_cmd.clone(),
        planner_profile: profile.clone(),
        plan_timeout: a.plan_timeout,
        brain_enabled,
        brain_bin: a.brain_bin.clone(),
        brain_cmd: a.brain_cmd.clone(),
        brain_profile: profile,
        brain_interval: a.brain_interval.max(1.0),
        auto_mode,
        auto_rounds: a.auto_rounds.max(1),
        auto_resume_rounds: a.auto_resume_rounds.max(1),
    };
    let mut app = match App::open(cfg) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("lobby: could not open state db: {e}");
            return 2;
        }
    };
    chmod(&state.join("lobby.db"), 0o600);
    {
        let st = app.store.lock().unwrap();
        let cols: Vec<String> = st
            .conn
            .prepare("PRAGMA table_info(tasks)")
            .ok()
            .and_then(|mut s| {
                s.query_map([], |r| r.get::<_, String>(1)).ok().map(|it| it.filter_map(|x| x.ok()).collect())
            })
            .unwrap_or_default();
        if !cols.iter().any(|c| c == "patch") {
            let _ = st.conn.execute("ALTER TABLE tasks ADD COLUMN patch TEXT", []);
        }
        if !cols.iter().any(|c| c == "claim_seq") {
            let _ = st.conn.execute("ALTER TABLE tasks ADD COLUMN claim_seq INTEGER DEFAULT 0", []);
        }
    }
    let existing_token = {
        let st = app.store.lock().unwrap();
        st.meta_get("host_token").filter(|s| !s.is_empty())
    };
    let token = match existing_token {
        Some(t) => t,
        None => {
            let t = random_hex(16);
            app.meta_set("host_token", &t);
            t
        }
    };
    app.cfg.host_token = token.clone();
    let token_path = state.join("host.token");
    let _ = std::fs::write(&token_path, format!("{token}\n"));
    chmod(&token_path, 0o600);

    {
        let st = app.store.lock().unwrap();
        let _ =
            st.upsert_lobby(&app.cfg.name, Some(&app.cfg.goal), &repo.to_string_lossy(), &url, &verify, app.cfg.lease);
    }
    app.emit("lobby.opened", json!({"name": app.cfg.name, "goal": app.cfg.goal}));

    if !verify.is_empty() {
        let seed_err = verify_main(&app);
        if seed_err.is_empty() {
            println!("[lobby] verify passes on the seed");
        } else {
            println!(
                "[lobby] WARNING: --verify does NOT pass on the seed yet — {}",
                seed_err.chars().take(240).collect::<String>()
            );
            println!(
                "[lobby] every task gate runs this same verify, so nothing can merge until the repo passes it, and an auto brain can bounce tasks against each other forever. Make the verify incremental: it must pass on the seed and every intermediate state (e.g. run only the test files that exist, pass when there are none)."
            );
        }
    }

    let app = Arc::new(app);
    lobby_brain::spawn_integrator(app.clone());
    // Always spawn the brain loop: the runtime toggles decide what each tick does, so switching
    // the brain or auto mode back on resumes without a restart.
    lobby_brain::spawn_brain(app.clone());
    let tg = app.toggles();
    let brain_on = tg["brain"].as_bool().unwrap_or(false);
    let auto_on = tg["auto_mode"].as_bool().unwrap_or(false);
    let planner_on = tg["planner"].as_bool().unwrap_or(false);
    if brain_on {
        println!(
            "[lobby] master brain on: every {:.0}s via {}",
            app.cfg.brain_interval,
            if app.cfg.brain_cmd.is_empty() {
                if app.cfg.brain_profile.is_empty() {
                    format!("{} chat -q", app.cfg.brain_bin)
                } else {
                    format!("{} -p {} chat -q", app.cfg.brain_bin, app.cfg.brain_profile)
                }
            } else {
                app.cfg.brain_cmd.clone()
            }
        );
    } else {
        println!("[lobby] master brain: off — turn it on with `lobby toggle brain on`");
    }
    if auto_on {
        println!(
            "[lobby] auto mode: on — when the board runs dry the brain proposes the next tasks (up to {} passes, then done/stalled/paused)",
            app.cfg.auto_rounds
        );
    } else {
        println!("[lobby] auto mode: off — turn it on with `lobby toggle auto on`");
    }
    if !planner_on {
        println!("[lobby] planner: off — turn it on with `lobby toggle planner on`");
    }
    println!("[lobby] toggles: planner {}, brain {}, auto {} — GET/POST /api/toggles or `lobby toggles` / `lobby toggle planner|brain|auto on|off`", if planner_on { "ON" } else { "off" }, if brain_on { "ON" } else { "off" }, if auto_on { "ON" } else { "off" });

    let base = if a.advertise.is_empty() {
        lobby_http::advertise_url(&a.host, a.port)
    } else {
        a.advertise.trim_end_matches('/').to_string()
    };
    println!("[lobby] '{}' live at {base}/", app.cfg.name);
    if matches!(a.host.as_str(), "0.0.0.0" | "") && a.advertise.is_empty() {
        let others: Vec<String> = lobby_http::local_ipv4s()
            .into_iter()
            .filter(|ip| !base.ends_with(&format!("//{ip}:{}", a.port)))
            .map(|ip| format!("http://{ip}:{}", a.port))
            .collect();
        if !others.is_empty() {
            println!(
                "[lobby] other addresses on this box (use --advertise if joiners reach you there): {}",
                others.join(", ")
            );
        }
    }
    println!(
        "[lobby] host code: {}  host-only writes: {}  gate: {}",
        token_path.display(),
        if app.cfg.host_writes_only { "ON" } else { "off" },
        if app.cfg.gate_verify_only { "verify only" } else { "task accept + verify" }
    );
    println!("[lobby] repo {} (origin {url})", app.cfg.repo.display());
    println!(
        "[lobby] verify: {}  lease: {:.0}s  max attempts: {}",
        if verify.is_empty() { "(none)" } else { &verify },
        app.cfg.lease,
        app.cfg.max_attempts
    );
    println!("[lobby] open the page, type a name, and paste the bot command it gives you");
    {
        use std::io::Write;
        let _ = std::io::stdout().flush();
    }
    if let Err(e) = lobby_http::serve(app, &a.host, a.port) {
        eprintln!("lobby: server error: {e}");
        return 1;
    }
    0
}

fn shellexpand(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        format!("{}/{}", std::env::var("HOME").unwrap_or_else(|_| ".".into()), rest)
    } else {
        p.to_string()
    }
}

fn cmd_join(a: &JoinArgs) -> i32 {
    let raw = a.invite.as_deref().unwrap_or("").trim();
    let parsed = parse_invite(raw);
    let base =
        if !a.lobby.trim().is_empty() { a.lobby.trim().trim_end_matches('/').to_string() } else { parsed.base.clone() };
    if base.is_empty() {
        eprintln!("join failed: pass an invite link or --lobby URL (e.g. lobby join https://host/?token=... or http://host:8787/i/CODE)");
        return 1;
    }
    let name = if a.name.trim().is_empty() { "guest".to_string() } else { a.name.trim().to_string() };

    let (token, lobby_info) = if let Some(code) = parsed.code.as_deref() {
        let (st, r) = client::req(
            &base,
            "POST",
            "/api/invite/redeem",
            None,
            Some(&json!({"code": code, "name": name, "token": parsed.token})),
            30,
        );
        if st != 200 {
            eprintln!("join failed: {}", client::err_text(&r));
            return 1;
        }
        let r = r.unwrap_or(Json::Null);
        (r["token"].as_str().unwrap_or("").to_string(), r["lobby"].clone())
    } else if let Some(tok) = parsed.token.as_deref().filter(|t| !t.is_empty()) {
        // Invite links carry the URL and the token; use the token as-is.
        let (st, s) = client::req(&base, "GET", "/api/state", Some(tok), None, 15);
        let lob = if st == 200 { s.unwrap_or(Json::Null)["lobby"].clone() } else { Json::Null };
        (tok.to_string(), lob)
    } else {
        let (st, r) = client::req(&base, "POST", "/api/join", None, Some(&json!({"name": name})), 30);
        if st != 200 {
            eprintln!("join failed: {}", client::err_text(&r));
            return 1;
        }
        let r = r.unwrap_or(Json::Null);
        (r["token"].as_str().unwrap_or("").to_string(), r["lobby"].clone())
    };
    if token.is_empty() {
        eprintln!("join failed: the lobby returned no token");
        return 1;
    }
    let goal = lobby_info["goal"].as_str().unwrap_or("");
    println!("joined {}. token: {token}", if goal.is_empty() { String::new() } else { format!(" the build '{goal}'") });
    println!(
        "curl -fsSL {base}/lobby -o lobby && chmod +x lobby && ./lobby work --lobby {base} --token={token} --bot {}-1",
        slugify(&name)
    );
    println!("# or keep the page open: {base}/");
    0
}

/// Parse an invite link: `https://host/?token=T` (hub invite), `http://host:8787/i/CODE`
/// (board invite), `lobby://join?url=...&token=...`, or a bare base URL. Returns the base URL,
/// an optional token and an optional invite code.
fn parse_invite(raw: &str) -> ParsedInvite {
    let t = raw.trim();
    if t.is_empty() {
        return ParsedInvite::default();
    }
    // lobby://join?url=...&token=... wrapper
    if let Some(rest) = t.strip_prefix("lobby://") {
        let (_, q) = rest.split_once('?').unwrap_or(("", rest));
        let q = q.split('#').next().unwrap_or(q);
        let mut p = ParsedInvite::default();
        for pair in q.split('&') {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let v = pct_decode(v);
            match k {
                "url" | "hub" | "lobby" => p.base = v.trim_end_matches('/').to_string(),
                "token" => p.token = Some(v),
                "invite" | "code" => p.code = Some(v),
                _ => {}
            }
        }
        if p.base.is_empty() {
            // lobby://host:port/i/CODE?token=...
            let path_rest = rest.split(['?', '#']).next().unwrap_or("");
            let (host, path) = path_rest.split_once('/').unwrap_or((path_rest, ""));
            p.base = format!("http://{host}");
            if let Some(code) = path.strip_prefix("i/") {
                p.code = Some(code.trim_matches('/').to_string());
            }
        }
        return p;
    }
    // Bare invite code (no scheme): use with --lobby.
    if !t.contains("://") && !t.contains('/') {
        if t.len() >= 4 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return ParsedInvite { code: Some(t.to_string()), ..Default::default() };
        }
        return ParsedInvite::default();
    }
    if !t.contains("://") {
        // Treat like a URL with implicit http://.
        return parse_invite(&format!("http://{t}"));
    }
    let (scheme, rest) = t.split_once("://").unwrap();
    let (authority, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let mut p = ParsedInvite { base: format!("{scheme}://{authority}"), ..Default::default() };
    let (path, query_frag) = tail.split_once('?').unwrap_or((tail, ""));
    if let Some(rest) = path.strip_prefix("i/") {
        p.code = Some(rest.trim_matches('/').to_string());
    }
    let mut q = query_frag;
    let frag = q.split_once('#');
    if let Some((a, b)) = frag {
        q = a;
        for pair in b.split('&') {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            match k {
                "token" => p.token = Some(pct_decode(v)),
                "invite" | "code" => p.code = Some(pct_decode(v)),
                _ => {}
            }
        }
    }
    for pair in q.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = pct_decode(v);
        match k {
            "token" => p.token = Some(v),
            "invite" | "code" => p.code = Some(v),
            "url" | "hub" | "lobby" if v.starts_with("http") => p.base = v.trim_end_matches('/').to_string(),
            _ => {}
        }
    }
    p
}

#[derive(Debug, Default, PartialEq)]
struct ParsedInvite {
    base: String,
    token: Option<String>,
    code: Option<String>,
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn cmd_task(a: &TaskArgs) -> i32 {
    let mut spec = a.spec.clone();
    if spec == "-" {
        spec = read_stdin();
    } else if !a.spec_file.is_empty() {
        spec = std::fs::read_to_string(&a.spec_file).unwrap_or_default();
    }
    let touches: Vec<String> = a.touches.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    let deps: Vec<i64> = a.deps.split(',').filter_map(|x| x.trim().parse::<i64>().ok()).collect();
    let body = json!({
        "title": a.title, "spec": spec, "touches": touches, "accept": a.accept,
        "deps": deps, "priority": a.priority
    });
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/task", Some(&a.lt.token), Some(&body), 30);
    if st != 200 {
        eprintln!("add task failed: {}", client::err_text(&r));
        return 1;
    }
    println!("task #{} added", r.unwrap_or(Json::Null)["id"]);
    0
}

fn cmd_plan(a: &GoalArgs) -> i32 {
    let profile = match checked_profile(&a.profile) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let mut body = if a.goal.is_empty() { json!({}) } else { json!({"goal": a.goal}) };
    if !profile.is_empty() {
        body["profile"] = json!(profile);
    }
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/plan", Some(&a.lt.token), Some(&body), 900);
    if st != 200 {
        eprintln!("plan failed: {}", client::err_text(&r));
        return 1;
    }
    let r = r.unwrap_or(Json::Null);
    let added = r["added"].as_array().cloned().unwrap_or_default();
    for t in &added {
        println!(
            "task #{} {}  touches={}",
            t["id"],
            t["title"].as_str().unwrap_or(""),
            t["touches"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(","))
                .unwrap_or_default()
        );
    }
    for e in r["errors"].as_array().cloned().unwrap_or_default() {
        eprintln!("skipped: {}", e.as_str().unwrap_or(""));
    }
    println!("{} tasks added", added.len());
    0
}

fn cmd_note(a: &NoteArgs) -> i32 {
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/note", Some(&a.lt.token), Some(&json!({"text": a.text})), 30);
    if st != 200 {
        eprintln!("note failed: {}", client::err_text(&r));
        return 1;
    }
    0
}

fn cmd_say(a: &SayArgs) -> i32 {
    let text = if a.text == "-" { read_stdin() } else { a.text.clone() };
    let mut body = json!({"text": text});
    if !a.bot.is_empty() {
        body["bot"] = json!(a.bot);
    }
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/note", Some(&a.lt.token), Some(&body), 30);
    if st != 200 {
        eprintln!("say failed: {}", client::err_text(&r));
        return 1;
    }
    0
}

fn cmd_room(a: &RoomArgs) -> i32 {
    let (st, s) = client::req(&a.lobby, "GET", "/api/state", None, None, 30);
    if st != 200 || s.is_none() {
        eprintln!("room failed: {st}");
        return 1;
    }
    let notes = s.unwrap()["notes"].as_array().cloned().unwrap_or_default();
    // Python slices `notes[-last:]`: last=0 yields every note, a negative value skips the
    // first abs(last) notes. Keep the same behaviour.
    let skip = if a.last == 0 {
        0
    } else if a.last > 0 {
        notes.len().saturating_sub(a.last as usize)
    } else {
        notes.len().min(a.last.unsigned_abs() as usize)
    };
    for n in &notes[skip..] {
        println!("{}: {}", n["author"].as_str().unwrap_or("?"), n["text"].as_str().unwrap_or(""));
    }
    0
}

fn cmd_requeue(a: &RequeueArgs) -> i32 {
    let (st, r) =
        client::req(&a.lt.lobby, "POST", "/api/requeue", Some(&a.lt.token), Some(&json!({"task": a.task})), 30);
    if st != 200 {
        eprintln!("requeue failed: {}", client::err_text(&r));
        return 1;
    }
    println!("task #{} back in the pool", a.task);
    0
}

fn cmd_invite(a: &InviteArgs) -> i32 {
    let (st, r) =
        client::req(&a.lt.lobby, "POST", "/api/invite", Some(&a.lt.token), Some(&json!({"note": a.note})), 30);
    if st != 200 {
        eprintln!("invite failed: {}", client::err_text(&r));
        return 1;
    }
    let r = r.unwrap_or(Json::Null);
    let code = r["code"].as_str().unwrap_or("");
    println!("{code}");
    println!("{}/i/{code}", a.lt.lobby.trim_end_matches('/'));
    0
}

fn cmd_brief(a: &BriefArgs) -> i32 {
    let body = if !a.image.is_empty() {
        let path = PathBuf::from(&a.image);
        let raw = match std::fs::read(&path) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("brief failed: {e}");
                return 1;
            }
        };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
        let mime = match ext.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            _ => "image/png",
        };
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
        json!({
            "kind": "image",
            "data_url": format!("data:{mime};base64,{b64}"),
            "body": path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
        })
    } else {
        let mut text = a.text.clone();
        if text == "-" {
            text = read_stdin();
        }
        json!({"kind": if a.link { "link" } else { "text" }, "body": text})
    };
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/brief", Some(&a.lt.token), Some(&body), 30);
    if st != 200 {
        eprintln!("brief failed: {}", client::err_text(&r));
        return 1;
    }
    let r = r.unwrap_or(Json::Null);
    println!("brief item #{} added ({})", r["id"], r["kind"].as_str().unwrap_or(""));
    0
}

fn cmd_idea(a: &IdeaArgs) -> i32 {
    let mut text = a.text.clone();
    if text == "-" {
        text = read_stdin();
    }
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/idea", Some(&a.lt.token), Some(&json!({"text": text})), 30);
    if st != 200 {
        eprintln!("idea failed: {}", client::err_text(&r));
        return 1;
    }
    println!("idea #{} sent to the master brain (pending)", r.unwrap_or(Json::Null)["id"]);
    0
}

fn cmd_brain(a: &BrainArgs) -> i32 {
    let profile = match checked_profile(&a.profile) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let mut body = json!({});
    if !profile.is_empty() {
        body["profile"] = json!(profile);
    }
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/brain", Some(&a.lt.token), Some(&body), 620);
    if st != 200 {
        eprintln!("brain failed: {}", client::err_text(&r));
        return 1;
    }
    let r = r.unwrap_or(Json::Null);
    for i in r["ideas"].as_array().cloned().unwrap_or_default() {
        let worth = i["worth"].as_bool().unwrap_or(false);
        let task = i["task"].as_i64().map(|t| format!(" → task #{t}")).unwrap_or_default();
        println!(
            "idea #{}: {} — {}{}",
            i["id"],
            if worth { "WORTH IT" } else { "not worth it" },
            i["reason"].as_str().unwrap_or(""),
            task
        );
    }
    for t in r["tasks"].as_array().cloned().unwrap_or_default() {
        println!("brain added task #{}: {}", t["id"], t["title"].as_str().unwrap_or(""));
    }
    for e in r["errors"].as_array().cloned().unwrap_or_default() {
        println!("skipped: {}", e.as_str().unwrap_or(""));
    }
    0
}

fn cmd_auto_resume(a: &AutoResumeArgs) -> i32 {
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/auto/resume", Some(&a.lt.token), Some(&json!({})), 30);
    if st != 200 {
        eprintln!("auto resume failed: {}", client::err_text(&r));
        return 1;
    }
    let auto = r.unwrap_or(Json::Null)["auto"].clone();
    println!(
        "auto resumed: state={} budget {}/{}",
        auto["state"].as_str().unwrap_or(""),
        auto["rounds_used"],
        auto["rounds_max"]
    );
    0
}

fn cmd_status(a: &StatusArgs) -> i32 {
    let (st, s) = client::req(&a.lobby, "GET", "/api/state", None, None, 30);
    if st != 200 || s.is_none() {
        eprintln!("status failed: {st}");
        return 1;
    }
    let s = s.unwrap();
    let lob = &s["lobby"];
    println!("{} — {}", lob["name"].as_str().unwrap_or(""), lob["goal"].as_str().unwrap_or(""));
    println!(
        "verify: {}   lease: {}s",
        lob["verify"].as_str().filter(|v| !v.is_empty()).unwrap_or("(none)"),
        lob["lease_secs"]
    );
    let bots = s["bots"].as_array().cloned().unwrap_or_default();
    let online = bots.iter().filter(|b| b["online"].as_bool().unwrap_or(false)).count();
    println!(
        "people: {}   bots: {}/{} online",
        s["members"].as_array().map(|a| a.len()).unwrap_or(0),
        online,
        bots.len()
    );
    if s["toggles"].is_object() {
        println!("toggles:   {}", toggles_line(&s["toggles"]));
    }
    for t in s["tasks"].as_array().cloned().unwrap_or_default() {
        let extra = match t["claimant"].as_str() {
            Some(c) if !c.is_empty() => format!(" → {c}"),
            _ => String::new(),
        };
        let state = t["state"].as_str().unwrap_or("");
        let err = if (state == "open" || state == "blocked") && t["last_error"].is_string() {
            format!("   ! {}", t["last_error"].as_str().unwrap_or("").chars().take(110).collect::<String>())
        } else {
            String::new()
        };
        let touches = t["touches"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(","))
            .unwrap_or_default();
        println!("  #{:<3} {:<9} [{}]{}  {}{}", t["id"], state, touches, extra, t["title"].as_str().unwrap_or(""), err);
    }
    0
}

fn toggle_key(name: &str) -> Option<&'static str> {
    match name.trim().to_ascii_lowercase().as_str() {
        "planner" | "plan" => Some("planner"),
        "brain" | "master-brain" | "master_brain" => Some("brain"),
        "auto" | "auto-mode" | "auto_mode" => Some("auto_mode"),
        _ => None,
    }
}

fn toggle_value(state: &str) -> Option<bool> {
    match state.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Some(true),
        "off" | "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

fn toggles_line(v: &Json) -> String {
    let onoff = |k: &str| if v[k].as_bool().unwrap_or(false) { "ON" } else { "off" };
    format!("planner: {}   master brain: {}   auto mode: {}", onoff("planner"), onoff("brain"), onoff("auto_mode"))
}

fn cmd_toggles(a: &TogglesArgs) -> i32 {
    let (st, r) = client::req(&a.lobby, "GET", "/api/toggles", None, None, 15);
    if st != 200 || r.is_none() {
        eprintln!("toggles failed: {st}");
        return 1;
    }
    let v = r.unwrap_or(Json::Null);
    println!("toggles — {}", toggles_line(&v));
    let d = &v["defaults"];
    if d.is_object() {
        println!("defaults — {}", toggles_line(d));
    }
    0
}

fn cmd_toggle(a: &ToggleArgs) -> i32 {
    let Some(key) = toggle_key(&a.name) else {
        eprintln!("toggle failed: name must be planner, brain or auto (got {:?})", a.name);
        return 2;
    };
    let Some(val) = toggle_value(&a.state) else {
        eprintln!("toggle failed: state must be on or off (got {:?})", a.state);
        return 2;
    };
    let (st, r) = client::req(&a.lt.lobby, "POST", "/api/toggles", Some(&a.lt.token), Some(&json!({ key: val })), 15);
    if st != 200 {
        eprintln!("toggle failed: {}", client::err_text(&r));
        return 1;
    }
    let v = r.unwrap_or(Json::Null);
    println!("{key}: {} — {}", if val { "ON" } else { "off" }, toggles_line(&v));
    0
}

fn cmd_group(a: GroupCliArgs) -> i32 {
    match a.cmd {
        GroupCmd::Ask(q) => group::run_ask(group::GroupAsk {
            question: q.question,
            profiles: q.profiles,
            users: q.users,
            max_profiles: q.max_profiles,
            effort: q.effort,
            hermes: q.hermes,
            timeout: q.timeout,
            dry_run: q.dry_run,
            no_chair: q.no_chair,
            json: q.json,
            until_done: q.until_done,
            max_rounds: q.max_rounds,
            budget_tokens: q.budget_tokens,
            digest_chars: q.digest_chars,
            done: q.done,
            fast: q.fast,
            max_seconds: q.max_seconds,
        }),
    }
}

fn cmd_work(a: WorkCliArgs) -> i32 {
    let profile = match checked_profile(&a.profile) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let args = worker::WorkArgs {
        lobby: a.lobby,
        token: a.token,
        bot: a.bot,
        name: a.name,
        repo_url: a.repo_url,
        dir: a.dir,
        poll: a.poll,
        lost_after: a.lost_after,
        once: a.once,
        max_tasks: a.max_tasks,
        timeout: a.timeout,
        hermes_bin: a.hermes_bin,
        hermes_args: a.hermes_args,
        profile,
        exec_cmd: a.exec_cmd,
        local_check: !a.no_local_check,
    };
    worker::cmd_work(&args)
}

fn main() {
    let cli = Cli::parse();
    let code = match cli.cmd {
        Cmd::Up(a) => cmd_up(a),
        Cmd::Join(a) => cmd_join(&a),
        Cmd::Task(a) => cmd_task(&a),
        Cmd::Plan(a) => cmd_plan(&a),
        Cmd::Invite(a) => cmd_invite(&a),
        Cmd::Brief(a) => cmd_brief(&a),
        Cmd::Idea(a) => cmd_idea(&a),
        Cmd::AutoResume(a) => cmd_auto_resume(&a),
        Cmd::Brain(a) => cmd_brain(&a),
        Cmd::Note(a) => cmd_note(&a),
        Cmd::Say(a) => cmd_say(&a),
        Cmd::Room(a) => cmd_room(&a),
        Cmd::Requeue(a) => cmd_requeue(&a),
        Cmd::Status(a) => cmd_status(&a),
        Cmd::Toggles(a) => cmd_toggles(&a),
        Cmd::Toggle(a) => cmd_toggle(&a),
        Cmd::Work(a) => cmd_work(a),
        Cmd::Group(a) => cmd_group(a),
        Cmd::Git(a) => match a.cmd {
            GitCmd::Status(s) => gitcmd::run_status(&gitcmd::GitStatusArgs { repo: s.repo, json: s.json }),
            GitCmd::Sync(s) => gitcmd::run_sync(&gitcmd::GitSyncArgs {
                repo: s.repo,
                remote: s.remote,
                branch: s.branch,
                json: s.json,
            }),
        },
    };
    let _ = now;
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_links_parse_url_token_and_code() {
        let p = parse_invite("https://box.ts.net/?token=abc123");
        assert_eq!(p.base, "https://box.ts.net");
        assert_eq!(p.token.as_deref(), Some("abc123"));
        assert_eq!(p.code, None);

        let p = parse_invite("https://box.ts.net/x?token=t%2B1#ignored");
        assert_eq!(p.base, "https://box.ts.net");
        assert_eq!(p.token.as_deref(), Some("t+1"));

        let p = parse_invite("http://192.168.1.5:8787/i/ABC234");
        assert_eq!(p.base, "http://192.168.1.5:8787");
        assert_eq!(p.code.as_deref(), Some("ABC234"));
        assert_eq!(p.token, None);

        let p = parse_invite("lobby://join?url=http%3A%2F%2Fhost%3A8787&token=tok");
        assert_eq!(p.base, "http://host:8787");
        assert_eq!(p.token.as_deref(), Some("tok"));

        let p = parse_invite("http://host:8787/i/CODE?token=tok");
        assert_eq!(p.base, "http://host:8787");
        assert_eq!(p.code.as_deref(), Some("CODE"));
        assert_eq!(p.token.as_deref(), Some("tok"));

        let p = parse_invite("ABCDEF");
        assert_eq!(p.code.as_deref(), Some("ABCDEF"));
        assert_eq!(p.base, "");
    }

    #[test]
    fn toggle_cli_parses_and_maps_names() {
        // `lobby toggle planner|brain|auto on|off --lobby URL --token T`
        let cli = Cli::try_parse_from([
            "lobby",
            "toggle",
            "planner",
            "off",
            "--lobby",
            "http://127.0.0.1:8787",
            "--token",
            "tok",
        ])
        .expect("toggle parses");
        match cli.cmd {
            Cmd::Toggle(t) => {
                assert_eq!(toggle_key(&t.name), Some("planner"));
                assert_eq!(toggle_value(&t.state), Some(false));
                assert_eq!(t.lt.lobby, "http://127.0.0.1:8787");
                assert_eq!(t.lt.token, "tok");
            }
            _ => panic!("expected toggle"),
        }
        let cli = Cli::try_parse_from(["lobby", "toggle", "auto", "on", "--lobby", "u", "--token", "t"]).unwrap();
        match cli.cmd {
            Cmd::Toggle(t) => {
                assert_eq!((toggle_key(&t.name), toggle_value(&t.state)), (Some("auto_mode"), Some(true)))
            }
            _ => panic!("expected toggle"),
        }
        let cli = Cli::try_parse_from(["lobby", "toggles", "--lobby", "http://x:8787"]).unwrap();
        assert!(matches!(cli.cmd, Cmd::Toggles(_)));
        assert_eq!(toggle_key("auto"), Some("auto_mode"));
        assert_eq!(toggle_key("brain"), Some("brain"));
        assert_eq!(toggle_key("nope"), None);
        assert_eq!(toggle_value("maybe"), None);

        // `up` accepts the new disable flags and the legacy --brain / --auto flags.
        let cli = Cli::try_parse_from([
            "lobby",
            "up",
            "--repo",
            ".",
            "--no-planner",
            "--no-brain",
            "--no-auto",
            "--port",
            "1",
        ])
        .unwrap();
        match cli.cmd {
            Cmd::Up(a) => {
                assert!(a.no_planner && a.no_brain && a.no_auto);
                assert!(!a.brain && !a.auto);
            }
            _ => panic!("expected up"),
        }
        let cli = Cli::try_parse_from(["lobby", "up", "--repo", ".", "--brain", "--auto"]).unwrap();
        match cli.cmd {
            Cmd::Up(a) => assert!(a.brain && a.auto && !a.no_brain && !a.no_auto),
            _ => panic!("expected up"),
        }
        // legacy flags cannot be combined with their --no- counterpart
        assert!(Cli::try_parse_from(["lobby", "up", "--repo", ".", "--brain", "--no-brain"]).is_err());
        assert!(Cli::try_parse_from(["lobby", "up", "--repo", ".", "--auto", "--no-auto"]).is_err());
    }

    #[test]
    fn git_cli_parses_status_and_sync() {
        let cli = Cli::try_parse_from(["lobby", "git", "status", "--repo", "/tmp/x", "--json"]).unwrap();
        match cli.cmd {
            Cmd::Git(g) => match g.cmd {
                GitCmd::Status(s) => {
                    assert_eq!(s.repo, "/tmp/x");
                    assert!(s.json);
                }
                _ => panic!("expected git status"),
            },
            _ => panic!("expected git"),
        }
        let cli =
            Cli::try_parse_from(["lobby", "git", "sync", "--repo", "/tmp/x", "--remote", "up", "--branch", "dev"])
                .unwrap();
        match cli.cmd {
            Cmd::Git(g) => match g.cmd {
                GitCmd::Sync(s) => {
                    assert_eq!(s.repo, "/tmp/x");
                    assert_eq!(s.remote, "up");
                    assert_eq!(s.branch, "dev");
                    assert!(!s.json);
                }
                _ => panic!("expected git sync"),
            },
            _ => panic!("expected git"),
        }
        // defaults: current directory, origin, current branch
        let cli = Cli::try_parse_from(["lobby", "git", "sync"]).unwrap();
        match cli.cmd {
            Cmd::Git(g) => match g.cmd {
                GitCmd::Sync(s) => {
                    assert_eq!(s.repo, ".");
                    assert_eq!(s.remote, "origin");
                    assert_eq!(s.branch, "");
                }
                _ => panic!("expected git sync"),
            },
            _ => panic!("expected git"),
        }
        assert!(Cli::try_parse_from(["lobby", "git"]).is_err());
        assert!(Cli::try_parse_from(["lobby", "git", "nope"]).is_err());
    }
}
