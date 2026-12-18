//! `App`: the shared server state — config, SQLite store, SSE subscribers, the planner and
//! brain mutexes and the brain wake signal. Everything the HTTP/gate/brain layers do goes
//! through this one object (the Python used module globals + `LOCK`).

use crate::config::Config;
use crate::scope as rules_scope;
use crate::store::{now, Store};
use rusqlite::params;
use serde_json::{json, Value as Json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Condvar, Mutex};

pub struct App {
    pub cfg: Config,
    pub store: Mutex<Store>,
    pub subs: Mutex<Vec<(u64, mpsc::SyncSender<String>)>>,
    next_sub: AtomicU64,
    pub plan_lock: Mutex<()>,
    pub brain_lock: Mutex<()>,
    pub brain_wake: (Mutex<bool>, Condvar),
}

impl App {
    pub fn open(cfg: Config) -> rusqlite::Result<App> {
        let store = Store::open(&cfg.state_dir.join("lobby.db"))?;
        Ok(App {
            cfg,
            store: Mutex::new(store),
            subs: Mutex::new(Vec::new()),
            next_sub: AtomicU64::new(1),
            plan_lock: Mutex::new(()),
            brain_lock: Mutex::new(()),
            brain_wake: (Mutex::new(false), Condvar::new()),
        })
    }

    // ------------------------------------------------------------------ events
    pub fn emit(&self, kind: &str, data: Json) {
        let ts = now();
        let raw = serde_json::to_string(&data).unwrap_or_else(|_| "{}".into());
        let id = {
            let st = self.store.lock().unwrap();
            st.insert_event(ts, kind, &raw).unwrap_or(0)
        };
        let msg = serde_json::to_string(&json!({
            "id": id, "ts": ts, "kind": kind, "data": data
        }))
        .unwrap_or_default();
        {
            let mut subs = self.subs.lock().unwrap();
            subs.retain(|(_, tx)| tx.send(msg.clone()).is_ok());
        }
        if kind == "idea.created" || kind == "task.merged" {
            self.wake_brain();
        }
    }

    /// Register one SSE listener. A bounded queue (500) like the Python `queue.Queue(maxsize=500)`:
    /// a slow reader loses events instead of growing memory unboundedly.
    pub fn subscribe(&self) -> (u64, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::sync_channel(500);
        let id = self.next_sub.fetch_add(1, Ordering::SeqCst);
        self.subs.lock().unwrap().push((id, tx));
        (id, rx)
    }

    pub fn unsubscribe(&self, id: u64) {
        self.subs.lock().unwrap().retain(|(i, _)| *i != id);
    }

    // ------------------------------------------------------------------ brain wake
    pub fn wake_brain(&self) {
        let (lock, cv) = &self.brain_wake;
        let mut w = lock.lock().unwrap();
        *w = true;
        cv.notify_all();
    }

    /// Wait until woken or `timeout` elapses. Returns true when woken.
    pub fn wait_brain(&self, timeout: std::time::Duration) -> bool {
        let (lock, cv) = &self.brain_wake;
        let mut w = lock.lock().unwrap();
        if *w {
            *w = false;
            return true;
        }
        let (mut w2, _) = cv.wait_timeout(w, timeout).unwrap();
        let was = *w2;
        *w2 = false;
        was
    }

    // ------------------------------------------------------------------ primitives
    pub fn meta_get(&self, key: &str) -> Option<String> {
        self.store.lock().unwrap().meta_get(key)
    }

    pub fn meta_set(&self, key: &str, value: &str) {
        let st = self.store.lock().unwrap();
        let _ = st.meta_set(key, value);
    }

    pub fn lobby_row(&self) -> Json {
        self.store.lock().unwrap().lobby_row()
    }

    // ------------------------------------------------------------------ optional feature toggles
    // The config carries the defaults from the command line; a per-lobby toggle written to meta
    // overrides it and survives restarts (`GET/POST /api/toggles`).
    fn toggle_meta(&self, key: &str) -> Option<bool> {
        self.meta_get(key).and_then(|v| match v.trim() {
            "1" | "true" | "on" | "yes" => Some(true),
            "0" | "false" | "off" | "no" => Some(false),
            _ => None,
        })
    }

    pub fn planner_enabled(&self) -> bool {
        self.toggle_meta("toggle_planner").unwrap_or(self.cfg.planner_enabled)
    }

    pub fn brain_enabled(&self) -> bool {
        self.toggle_meta("toggle_brain").unwrap_or(self.cfg.brain_enabled)
    }

    pub fn auto_mode(&self) -> bool {
        self.toggle_meta("toggle_auto_mode").unwrap_or(self.cfg.auto_mode)
    }

    pub fn toggle_defaults(&self) -> Json {
        json!({
            "planner": self.cfg.planner_enabled,
            "brain": self.cfg.brain_enabled,
            "auto_mode": self.cfg.auto_mode,
        })
    }

    /// Current effective toggle state plus the lobby's defaults.
    pub fn toggles(&self) -> Json {
        json!({
            "planner": self.planner_enabled(),
            "brain": self.brain_enabled(),
            "auto_mode": self.auto_mode(),
            "defaults": self.toggle_defaults(),
        })
    }

    /// Persist toggle changes (`None` leaves a toggle alone) and wake the brain when the brain
    /// or auto mode is switched back on, so it resumes without a restart.
    pub fn set_toggles(&self, planner: Option<bool>, brain: Option<bool>, auto_mode: Option<bool>) -> Json {
        let before_brain = self.brain_enabled();
        let before_auto = self.auto_mode();
        if let Some(v) = planner {
            self.meta_set("toggle_planner", if v { "1" } else { "0" });
        }
        if let Some(v) = brain {
            self.meta_set("toggle_brain", if v { "1" } else { "0" });
        }
        if let Some(v) = auto_mode {
            self.meta_set("toggle_auto_mode", if v { "1" } else { "0" });
        }
        if (self.brain_enabled() && !before_brain) || (self.auto_mode() && !before_auto) {
            self.wake_brain();
        }
        self.toggles()
    }

    pub fn auto_status(&self) -> Json {
        if !self.auto_mode() {
            return json!({"mode": false});
        }
        let used: i64 = self.meta_get("auto_rounds_used").and_then(|s| s.parse().ok()).unwrap_or(0);
        let bonus: i64 = self.meta_get("auto_rounds_bonus").and_then(|s| s.parse().ok()).unwrap_or(0);
        json!({
            "mode": true,
            "state": self.meta_get("auto_state").filter(|s| !s.is_empty()).unwrap_or_else(|| "running".into()),
            "rounds_used": used,
            "rounds_max": self.cfg.auto_rounds + bonus,
            "summary": self.meta_get("auto_summary").unwrap_or_default(),
        })
    }

    pub fn reap_expired(&self, ts: f64) {
        let events = {
            let st = self.store.lock().unwrap();
            st.reap_expired(ts, self.cfg.max_attempts).unwrap_or_default()
        };
        for e in events {
            self.emit(e["kind"].as_str().unwrap_or("task.reaped"), e["data"].clone());
        }
    }

    pub fn claim_task(&self, bot: &str) -> Option<Json> {
        let ts = now();
        let require_scope = self.rules().is_some();
        let (task, events) = {
            let st = self.store.lock().unwrap();
            st.claim_task(bot, ts, self.cfg.lease, self.cfg.max_attempts, require_scope).unwrap_or((None, Vec::new()))
        };
        for e in events {
            self.emit(e["kind"].as_str().unwrap_or("task.claimed"), e["data"].clone());
        }
        task
    }

    // ------------------------------------------------------------------ build rules / scope gate
    pub fn rules(&self) -> Option<Json> {
        self.meta_get("build_rules").and_then(|s| serde_json::from_str::<Json>(&s).ok())
    }

    pub fn set_rules(&self, rules: &Json) {
        self.meta_set("build_rules", &rules.to_string());
    }

    pub fn scope_log(&self) -> Vec<Json> {
        self.meta_get("scope_log").and_then(|s| serde_json::from_str::<Vec<Json>>(&s).ok()).unwrap_or_default()
    }

    fn append_scope_log(&self, entry: Json) {
        let mut log = self.scope_log();
        log.push(entry);
        if log.len() > 300 {
            let drop_n = log.len() - 300;
            log.drain(0..drop_n);
        }
        if let Ok(raw) = serde_json::to_string(&log) {
            self.meta_set("scope_log", &raw);
        }
    }

    /// Check a proposal against the stored rules and record a rationale when supplied.
    /// Returns the check JSON (`verdict`, `reason`, `recorded`, `accepted`, `matched`).
    pub fn scope_check(&self, proposal: &str, rationale: Option<&str>) -> Json {
        let rules = self.rules();
        let mut out = rules_scope::check_scope(rules.as_ref(), proposal, rationale);
        let has = rationale.map(|r| !r.trim().is_empty()).unwrap_or(false);
        out["recorded"] = json!(has);
        if has {
            self.append_scope_log(json!({
                "ts": now(),
                "proposal": proposal.trim(),
                "rationale": rationale.unwrap_or("").trim(),
                "verdict": out["verdict"],
                "reason": out["reason"],
                "recorded": true,
                "matched": out["matched"],
            }));
        }
        out
    }

    /// Gate a newly created (or existing) task against the published rules. When no rules are
    /// published tasks keep the old behaviour and this returns None. Out-of-scope tasks are
    /// blocked with the gate reason; in-scope tasks get `scope_verdict=in_scope` so claims allow
    /// them.
    pub fn gate_task(&self, tid: i64, proposal: &str, rationale: Option<&str>) -> Option<Json> {
        let rules = self.rules();
        rules.as_ref()?;
        let out = self.scope_check(proposal, rationale);
        let verdict = out["verdict"].as_str().unwrap_or("out_of_scope").to_string();
        let reason = out["reason"].as_str().unwrap_or("").to_string();
        let blocked = verdict != "in_scope";
        let ts = now();
        {
            let st = self.store.lock().unwrap();
            let _ = st.set_task_scope(tid, &verdict, &reason, rationale, blocked, ts);
        }
        self.emit(
            "task.scope_checked",
            json!({
                "id": tid, "verdict": verdict, "reason": truncate(&reason, 300),
                "recorded": out["recorded"], "blocked": blocked
            }),
        );
        Some(out)
    }

    /// Re-classify every task that has not merged/submitted after rules are published/changed.
    pub fn apply_rules_to_tasks(&self) -> Vec<Json> {
        let Some(rules) = self.rules() else { return Vec::new() };
        let tasks = self.store.lock().unwrap().tasks_list();
        let mut out = Vec::new();
        for t in tasks {
            let state = t["state"].as_str().unwrap_or("");
            if state == "merged" || state == "submitted" {
                continue;
            }
            let tid = t["id"].as_i64().unwrap_or(0);
            if tid == 0 {
                continue;
            }
            let proposal = format!("{} {}", t["title"].as_str().unwrap_or(""), t["spec"].as_str().unwrap_or(""));
            let rationale = t["scope_rationale"].as_str().filter(|s| !s.trim().is_empty());
            let mut check = rules_scope::check_scope(Some(&rules), &proposal, rationale);
            let has = rationale.is_some();
            check["recorded"] = json!(has);
            let verdict = check["verdict"].as_str().unwrap_or("out_of_scope").to_string();
            let reason = check["reason"].as_str().unwrap_or("").to_string();
            let blocked = verdict != "in_scope";
            {
                let st = self.store.lock().unwrap();
                let _ = st.set_task_scope(tid, &verdict, &reason, rationale, blocked, now());
            }
            out.push(json!({"id": tid, "verdict": verdict, "reason": truncate(&reason, 200), "blocked": blocked}));
        }
        out
    }

    pub fn reject_task(&self, tid: i64, bot: Option<&str>, reason: &str) {
        let ts = now();
        let ev = {
            let st = self.store.lock().unwrap();
            st.reject_task(tid, bot, reason, ts, self.cfg.max_attempts).unwrap_or(None)
        };
        if let Some(e) = ev {
            self.emit(e["kind"].as_str().unwrap_or("task.rejected"), e["data"].clone());
        }
    }

    /// Validate + insert a task and emit `task.created` (Python `add_task`).
    pub fn add_task(
        &self,
        title: &str,
        spec: &str,
        accept: &str,
        touches: Option<Vec<String>>,
        deps: Vec<i64>,
        priority: i64,
    ) -> (Option<i64>, String) {
        let ts = now();
        let res = {
            let st = self.store.lock().unwrap();
            st.add_task(title, spec, accept, touches, deps, priority, ts)
        };
        match res {
            Ok((Some(tid), err)) => {
                let stored =
                    {
                        let st = self.store.lock().unwrap();
                        st.get_task(tid)
                            .map(|t| (t["title"].clone(), t["touches"].clone(), t["deps"].clone()))
                            .unwrap_or((json!(title), json!(["*"]), json!([])))
                    };
                self.emit("task.created", json!({"id": tid, "title": stored.0, "touches": stored.1, "deps": stored.2}));
                (Some(tid), err)
            }
            Ok((None, err)) => (None, err),
            Err(e) => (None, e.to_string()),
        }
    }

    pub fn snapshot(&self) -> Json {
        self.reap_expired(now());
        let t = now();
        let rules_now = self.rules();
        let scope_log_now: Vec<Json> = self.scope_log().into_iter().rev().take(25).collect();
        let mut snap = {
            let st = self.store.lock().unwrap();
            let mut lob = st.lobby_row();
            if let Some(o) = lob.as_object_mut() {
                o.remove("repo");
            }
            json!({
                "lobby": lob,
                "members": st.members_list(),
                "bots": st.bots_list(t),
                "tasks": st.tasks_list().into_iter().map(|mut d| {
                    if let Some(o) = d.as_object_mut() {
                        o.remove("patch");
                        o.remove("claim_seq");
                    }
                    d
                }).collect::<Vec<_>>(),
                "events": st.recent_events(80),
                "notes": st.notes_snapshot(40),
                "brief": st.brief_snapshot(),
                "ideas": st.ideas_snapshot(),
                "rules": rules_now,
                "scope_log": scope_log_now,
            })
        };
        // auto_status() takes the store lock itself: never call it while the guard is held.
        snap["auto"] = self.auto_status();
        snap["toggles"] = self.toggles();
        snap
    }

    pub fn member_from_token(&self, token: Option<&str>) -> Option<Json> {
        let t = token?;
        if t.is_empty() {
            return None;
        }
        if !self.cfg.host_token.is_empty() && t == self.cfg.host_token {
            return Some(json!({"token": self.cfg.host_token, "name": "host", "joined": 0, "role": "host"}));
        }
        self.store.lock().unwrap().member_row(t)
    }

    // ------------------------------------------------------------------ task/state helpers used by brain + gate
    pub fn update_task_merged(&self, tid: i64, note: &str) {
        let ts = now();
        {
            let st = self.store.lock().unwrap();
            let _ = st
                .conn
                .execute("UPDATE tasks SET state='merged', updated=?, last_error=NULL WHERE id=?", params![ts, tid]);
        }
        let title = {
            let st = self.store.lock().unwrap();
            st.get_task(tid).map(|t| t["title"].as_str().unwrap_or("").to_string()).unwrap_or_default()
        };
        let claimant = {
            let st = self.store.lock().unwrap();
            st.get_task(tid).and_then(|t| t["claimant"].as_str().map(|s| s.to_string())).unwrap_or_default()
        };
        self.emit("task.merged", json!({"id": tid, "title": title, "bot": claimant, "note": truncate(note, 200)}));
    }

    pub fn submit_task(&self, tid: i64, branch: &str, summary: &str, patch: Option<&str>) -> bool {
        let ts = now();
        let st = self.store.lock().unwrap();
        let changed = st
            .conn
            .execute(
                "UPDATE tasks SET state='submitted', branch=?, note=?, patch=?, updated=?,
                        lease_until=? WHERE id=?",
                params![branch, truncate(summary, 1000), patch, ts, ts + self.cfg.lease, tid],
            )
            .unwrap_or(0);
        drop(st);
        changed == 1
    }

    pub fn last_submitted(&self) -> Option<Json> {
        let rows = {
            let st = self.store.lock().unwrap();
            let mut stmt =
                st.conn.prepare("SELECT id FROM tasks WHERE state='submitted' ORDER BY updated, id LIMIT 1").ok()?;
            let ids: Vec<i64> = stmt.query_map([], |r| r.get::<_, i64>(0)).ok()?.filter_map(|x| x.ok()).collect();
            let mut out = None;
            if let Some(id) = ids.into_iter().next() {
                out = st.get_task(id);
            }
            out
        };
        rows
    }
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
