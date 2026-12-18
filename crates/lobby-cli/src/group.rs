//! `lobby group ask`: ask a group of Hermes profiles one question.
//!
//! Discovers the profiles under `~/.hermes/profiles` (no LLM needed), scores each one against the
//! question, selects a count that scales with the number of people/agents active in the group
//! (`--users`), assigns per-profile effort (top gets `high`, next two `medium`, the rest `low`),
//! runs the selected profiles in parallel through `hermes -p NAME chat -q ... -Q`, routes
//! `ASK <profile>: <question>` lines between profiles (max 2 hops, max 2 peer asks per original
//! answer), asks the `default` profile to chair a synthesis, and writes a receipt under
//! `~/.local/share/lobby/group-receipts/`.

use clap::ValueEnum;
use lobby_core::proc::run_program;
use lobby_core::profile::hermes_args;
use lobby_core::store::{random_hex, tail_chars};
use serde_json::{json, Value as Json};
use std::collections::{BTreeSet, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// How far down a profile's skills folder discovery walks.
pub const MAX_SKILL_DEPTH: usize = 6;
/// Bytes read from a SKILL.md (frontmatter lives at the top).
const SKILL_HEAD_BYTES: usize = 4096;
/// Peer asks allowed per original answer.
pub const MAX_PEER_ASKS: usize = 2;
/// Peer-ask chain depth (original answer -> hop 1 -> hop 2).
pub const MAX_HOPS: u32 = 2;

const STOPWORDS: &[&str] = &[
    "a", "about", "after", "all", "also", "an", "and", "any", "are", "as", "at", "be", "been", "but", "by", "can",
    "could", "did", "do", "does", "each", "for", "from", "get", "had", "has", "have", "here", "how", "if", "in",
    "into", "is", "it", "its", "just", "like", "make", "me", "more", "most", "my", "need", "no", "not", "of", "on",
    "one", "or", "our", "out", "over", "should", "so", "some", "than", "that", "the", "their", "them", "then", "there",
    "these", "they", "this", "those", "to", "two", "up", "use", "used", "using", "want", "was", "we", "were", "what",
    "when", "where", "which", "who", "why", "will", "with", "would", "you", "your",
];

const COMPLEX_WORDS: &[&str] = &[
    "analyse",
    "analyze",
    "architecture",
    "audit",
    "benchmark",
    "compare",
    "debug",
    "design",
    "evaluate",
    "implement",
    "migrate",
    "optimise",
    "optimize",
    "plan",
    "refactor",
    "review",
    "strategy",
    "tradeoff",
];

/// Effort levels; ordering is `Low < Medium < High`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effort {
    Low,
    Medium,
    High,
}

impl Effort {
    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
        }
    }
}

/// Clap value for `--effort`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum EffortFlag {
    Auto,
    Low,
    Medium,
    High,
}

impl EffortFlag {
    pub fn to_option(self) -> Option<Effort> {
        match self {
            EffortFlag::Auto => None,
            EffortFlag::Low => Some(Effort::Low),
            EffortFlag::Medium => Some(Effort::Medium),
            EffortFlag::High => Some(Effort::High),
        }
    }
}

/// What `--profiles` asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileRequest {
    Auto,
    All,
    List(Vec<String>),
}

pub fn parse_profiles_flag(raw: &str) -> ProfileRequest {
    let t = raw.trim();
    if t.is_empty() {
        ProfileRequest::Auto
    } else if t.eq_ignore_ascii_case("all") {
        ProfileRequest::All
    } else {
        let names: Vec<String> = t.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        if names.is_empty() {
            ProfileRequest::Auto
        } else {
            ProfileRequest::List(names)
        }
    }
}

// ------------------------------------------------------------------ tokenising and scoring

fn normalize_token(raw: &str) -> String {
    let s = raw.to_lowercase();
    // Cheap plural fold so "CLIs" and "CLI", "models" and "model" meet.
    if s.len() > 3
        && s.ends_with('s')
        && !s.ends_with("ss")
        && !(s.len() > 4 && (s.ends_with("us") || s.ends_with("is")))
    {
        s[..s.len() - 1].to_string()
    } else {
        s
    }
}

fn push_raw_token(out: &mut Vec<String>, raw: &str) {
    let t = normalize_token(raw);
    if t.chars().count() >= 2 && !STOPWORDS.contains(&t.as_str()) {
        out.push(t);
    }
}

/// Lowercase word tokens with stopwords dropped and a cheap plural fold.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            cur.extend(ch.to_lowercase());
        } else if !cur.is_empty() {
            push_raw_token(&mut out, &cur);
            cur.clear();
        }
    }
    if !cur.is_empty() {
        push_raw_token(&mut out, &cur);
    }
    out
}

fn unique_tokens(text: &str) -> Vec<String> {
    let set: BTreeSet<String> = tokenize(text).into_iter().collect();
    set.into_iter().collect()
}

/// One profile's lightweight index: role title + one-line role, skill names, keyword tokens.
#[derive(Debug, Clone)]
pub struct ProfileIndex {
    pub name: String,
    pub title: String,
    /// One-line role summary used in prompts and the plan.
    pub role: String,
    /// Skill names, sorted and deduplicated.
    pub skills: Vec<String>,
    /// Every unique keyword token across name, title, role and skills.
    pub keywords: Vec<String>,
    name_tokens: Vec<String>,
    role_tokens: Vec<String>,
    skill_name_tokens: Vec<String>,
    other_tokens: Vec<String>,
}

impl ProfileIndex {
    /// Build an index from the already-parsed role text and `(skill name, description)` pairs.
    pub fn from_parts(
        name: &str,
        title: &str,
        role_summary: &str,
        role_text: &str,
        skills: &[(String, String)],
    ) -> ProfileIndex {
        let name_tokens = unique_tokens(&format!("{name} {title}"));
        let role_tokens = unique_tokens(&format!("{title} {role_summary} {role_text}"));
        let mut skill_names: Vec<String> =
            skills.iter().map(|(n, _)| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
        skill_names.sort();
        skill_names.dedup();
        let skill_name_tokens = unique_tokens(&skill_names.join(" "));
        let descriptions: Vec<&str> = skills.iter().map(|(_, d)| d.as_str()).collect();
        let other_tokens = unique_tokens(&descriptions.join(" "));
        let mut all: BTreeSet<String> = BTreeSet::new();
        all.extend(name_tokens.iter().cloned());
        all.extend(role_tokens.iter().cloned());
        all.extend(skill_name_tokens.iter().cloned());
        all.extend(other_tokens.iter().cloned());
        ProfileIndex {
            name: name.to_string(),
            title: title.to_string(),
            role: role_summary.to_string(),
            skills: skill_names,
            keywords: all.into_iter().collect(),
            name_tokens,
            role_tokens,
            skill_name_tokens,
            other_tokens,
        }
    }

    /// Relevance score: each unique question token adds at most once per source (name 3, role 2,
    /// skill name 2, skill description 1). Presence, not repetition, so a profile with thousands
    /// of skills does not drown a focused one.
    pub fn score(&self, tokens: &[String]) -> u32 {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut total = 0u32;
        for t in tokens {
            if !seen.insert(t.as_str()) {
                continue;
            }
            if self.name_tokens.binary_search(t).is_ok() {
                total += 3;
            }
            if self.role_tokens.binary_search(t).is_ok() {
                total += 2;
            }
            if self.skill_name_tokens.binary_search(t).is_ok() {
                total += 2;
            }
            if self.other_tokens.binary_search(t).is_ok() {
                total += 1;
            }
        }
        total
    }
}

// ------------------------------------------------------------------ discovery

fn home_dir() -> PathBuf {
    std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."))
}

pub fn hermes_home() -> PathBuf {
    home_dir().join(".hermes")
}

pub fn receipts_dir() -> PathBuf {
    home_dir().join(".local/share/lobby/group-receipts")
}

/// Strip a trailing `(slug)` from a role title.
fn strip_parenthetical(s: &str) -> String {
    let t = s.trim();
    if let Some(open) = t.rfind('(') {
        if t.ends_with(')') {
            return t[..open].trim().to_string();
        }
    }
    t.to_string()
}

/// Parse `## Role — <Title> (<slug>)` and the role paragraph + `What this agent is for` bullets.
/// Returns `(title, one-line role, full role text for keywords)`.
pub fn parse_soul_role(soul: &str) -> Option<(String, String, String)> {
    let lines: Vec<&str> = soul.lines().collect();
    let start = lines.iter().position(|l| l.trim_start().starts_with("## Role"))?;
    let head = lines[start].trim_start().trim_start_matches('#').trim();
    let after = head.strip_prefix("Role").unwrap_or(head).trim();
    let title_raw = after.trim_start_matches(['—', '–', '-', ':', ' ']);
    let title = strip_parenthetical(title_raw);

    let mut paragraph: Vec<&str> = Vec::new();
    let mut bullets: Vec<&str> = Vec::new();
    let mut seen_sub = false;
    let mut in_what = true;
    for l in &lines[start + 1..] {
        let t = l.trim();
        if t.starts_with("## ") {
            break;
        }
        if t.starts_with("### ") {
            seen_sub = true;
            in_what = t.to_lowercase().contains("what this agent is for");
            continue;
        }
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if !seen_sub {
            paragraph.push(t);
        } else if in_what {
            bullets.push(t);
        }
    }
    let para_text = paragraph.join(" ");
    let summary = one_line_role(&para_text);
    let mut full = para_text;
    if !bullets.is_empty() {
        if !full.is_empty() {
            full.push(' ');
        }
        full.push_str(&bullets.join(" "));
    }
    Some((title, summary, full))
}

fn one_line_role(paragraph: &str) -> String {
    let p = paragraph.trim();
    let rest = if p.starts_with("You are ") {
        match p.find("agent.") {
            Some(idx) => p[idx + "agent.".len()..].trim(),
            None => p,
        }
    } else {
        p
    };
    clip(&rest.split_whitespace().collect::<Vec<_>>().join(" "), 180)
}

fn parse_yaml_description(text: &str) -> Option<String> {
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("description:") {
            let t = v.trim();
            if t.is_empty() || matches!(t, ">" | "|" | ">-" | "|-") {
                return None;
            }
            let unquoted = if t.len() >= 2
                && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
            {
                &t[1..t.len() - 1]
            } else {
                t
            };
            let out = unquoted.trim().to_string();
            if !out.is_empty() {
                return Some(out);
            }
        }
    }
    None
}

fn clean_yaml_scalar(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || matches!(t, ">" | "|" | ">-" | "|-") {
        return None;
    }
    let unquoted =
        if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\''))) {
            &t[1..t.len() - 1]
        } else {
            t
        };
    let out = unquoted.trim().to_string();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn parse_frontmatter(text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    if first.trim() != "---" {
        return (None, None);
    }
    let mut name = None;
    let mut desc = None;
    for l in lines {
        if l.trim() == "---" {
            break;
        }
        if let Some(v) = l.strip_prefix("name:") {
            name = clean_yaml_scalar(v);
        } else if let Some(v) = l.strip_prefix("description:") {
            desc = clean_yaml_scalar(v);
        }
    }
    (name, desc)
}

fn read_skill_meta(path: &Path) -> (Option<String>, Option<String>) {
    let Ok(f) = std::fs::File::open(path) else {
        return (None, None);
    };
    let mut buf = Vec::new();
    let _ = f.take(SKILL_HEAD_BYTES as u64).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    parse_frontmatter(&text)
}

fn walk_skills(dir: &Path, depth: usize, out: &mut Vec<(String, String)>) {
    if depth > MAX_SKILL_DEPTH {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let fname = e.file_name().to_string_lossy().to_string();
        if fname.starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else {
            continue;
        };
        if ft.is_dir() {
            if depth < MAX_SKILL_DEPTH {
                walk_skills(&e.path(), depth + 1, out);
            }
        } else if ft.is_file() && fname == "SKILL.md" {
            let (name, desc) = read_skill_meta(&e.path());
            let stem = e
                .path()
                .parent()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let n = name.filter(|s| !s.is_empty()).unwrap_or(stem);
            if !n.is_empty() {
                out.push((n, desc.unwrap_or_default()));
            }
        }
    }
}

fn collect_skills(root: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    if root.is_dir() {
        walk_skills(root, 0, &mut found);
    }
    found.sort();
    found.dedup_by(|a, b| a.0 == b.0);
    found
}

fn load_profile(dir: &Path, name: &str) -> ProfileIndex {
    let soul = std::fs::read_to_string(dir.join("SOUL.md")).unwrap_or_default();
    let (title, summary, full) = match parse_soul_role(&soul) {
        Some(v) => v,
        None => {
            let desc = std::fs::read_to_string(dir.join("profile.yaml")).ok().and_then(|t| parse_yaml_description(&t));
            match desc {
                Some(d) if !d.is_empty() => (name.to_string(), d.clone(), d),
                _ if name == "default" => (
                    "Default".to_string(),
                    "Master brain: default profile with every skill.".to_string(),
                    String::new(),
                ),
                _ => (name.to_string(), String::new(), String::new()),
            }
        }
    };
    let skills = collect_skills(&dir.join("skills"));
    ProfileIndex::from_parts(name, &title, &summary, &full, &skills)
}

/// Scan `<hermes>/profiles/*` (skip names starting with '.') and build the index. If no
/// `profiles/default` folder exists but `<hermes>/SOUL.md` (or `skills/`) does, the default
/// Hermes profile is added as `default` so the chair still works.
pub fn discover_profiles(hermes: &Path) -> Vec<ProfileIndex> {
    let mut out = Vec::new();
    let profiles_dir = hermes.join("profiles");
    let mut names: HashSet<String> = HashSet::new();
    if let Ok(rd) = std::fs::read_dir(&profiles_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            let dir = e.path();
            if !dir.join("SOUL.md").exists() && !dir.join("profile.yaml").exists() && !dir.join("skills").is_dir() {
                continue;
            }
            out.push(load_profile(&dir, &name));
            names.insert(name);
        }
    }
    if !names.contains("default") && (hermes.join("SOUL.md").exists() || hermes.join("skills").is_dir()) {
        out.push(load_profile(hermes, "default"));
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

// ------------------------------------------------------------------ effort and selection

fn floor_log2(n: u32) -> usize {
    if n <= 1 {
        0
    } else {
        (31 - n.leading_zeros()) as usize
    }
}

/// Question complexity triggers: long, multi-part, or a design/compare/implement/audit/why class
/// word. Any trigger raises the auto effort one level.
pub fn question_complex(question: &str) -> bool {
    let text = question.trim();
    let tokens = tokenize(text);
    let long = text.chars().count() >= 140 || tokens.len() >= 20;
    let multi = text.matches('?').count() >= 2
        || text.lines().filter(|l| !l.trim().is_empty()).count() >= 2
        || text.contains("; ");
    let complex_word = tokens.iter().any(|t| COMPLEX_WORDS.contains(&t.as_str()));
    long || multi || complex_word
}

/// Auto global effort: base from active users (1 = low, 2-3 = medium, 4+ = high), one level up
/// when the question is complex.
pub fn auto_global_effort(users: u32, question: &str) -> Effort {
    let base = if users <= 1 {
        Effort::Low
    } else if users <= 3 {
        Effort::Medium
    } else {
        Effort::High
    };
    if question_complex(question) {
        match base {
            Effort::Low => Effort::Medium,
            Effort::Medium => Effort::High,
            Effort::High => Effort::High,
        }
    } else {
        base
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEntry {
    pub profile: String,
    pub role: String,
    /// Number of indexed skills for this profile.
    pub skills: usize,
    /// Number of indexed keyword tokens for this profile.
    pub keywords: usize,
    pub score: u32,
    pub effort: Effort,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub users: u32,
    pub requested_effort: String,
    pub global_effort: Effort,
    pub k: usize,
    pub candidates: usize,
    pub top_bonus: u32,
    pub max_profiles: usize,
    pub selected: Vec<PlanEntry>,
    pub errors: Vec<String>,
}

/// Selection count for the auto/all modes: `clamp(2 + floor(log2(users)) + top_bonus, 2,
/// min(total, users + 2))`, then capped by `--max-profiles` (0 = no cap). A top profile scoring
/// at least twice the runner-up (and at least 2) adds one bonus slot. Explicit profile lists
/// select exactly the named profiles.
pub fn build_plan(
    profiles: &[ProfileIndex],
    question: &str,
    users: u32,
    request: &ProfileRequest,
    effort: Option<Effort>,
    max_profiles: usize,
) -> Plan {
    let users = users.max(1);
    let global = effort.unwrap_or_else(|| auto_global_effort(users, question));
    let requested_effort = effort.map(|e| e.as_str().to_string()).unwrap_or_else(|| "auto".to_string());
    let responders: Vec<&ProfileIndex> = profiles.iter().filter(|p| p.name != "default").collect();
    let tokens = unique_tokens(question);

    let mut errors = Vec::new();
    let chosen: Vec<&ProfileIndex> = match request {
        ProfileRequest::Auto | ProfileRequest::All => responders.clone(),
        ProfileRequest::List(names) => {
            let mut seen: HashSet<String> = HashSet::new();
            let mut picked = Vec::new();
            for name in names {
                if !seen.insert(name.clone()) {
                    continue;
                }
                if name == "default" {
                    errors.push("profile default is the chair, not a responder".to_string());
                    continue;
                }
                match responders.iter().find(|p| p.name == *name) {
                    Some(p) => picked.push(*p),
                    None => errors.push(format!("unknown profile: {name}")),
                }
            }
            picked
        }
    };

    let mut scored: Vec<(&ProfileIndex, u32)> = chosen.iter().map(|p| (*p, p.score(&tokens))).collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
    let total = scored.len();
    let top = scored.first().map(|x| x.1).unwrap_or(0);
    let second = scored.get(1).map(|x| x.1).unwrap_or(0);
    let top_bonus = u32::from(top >= 2 && top >= second.saturating_mul(2));

    let k_unclamped = if total == 0 {
        0
    } else {
        match request {
            ProfileRequest::List(_) => total,
            _ => {
                if matches!(request, ProfileRequest::All) && users as usize >= total {
                    total
                } else {
                    let lo = 2.min(total);
                    let hi = (users as usize).saturating_add(2).min(total).max(lo);
                    let raw = 2 + floor_log2(users) + top_bonus as usize;
                    raw.clamp(lo, hi)
                }
            }
        }
    };
    let cap = if max_profiles == 0 { usize::MAX } else { max_profiles };
    let k = k_unclamped.min(total).min(cap);

    let selected: Vec<PlanEntry> = scored
        .iter()
        .take(k)
        .enumerate()
        .map(|(i, (p, score))| {
            let tier = match i {
                0 => Effort::High,
                1 | 2 => Effort::Medium,
                _ => Effort::Low,
            };
            PlanEntry {
                profile: p.name.clone(),
                role: p.role.clone(),
                skills: p.skills.len(),
                keywords: p.keywords.len(),
                score: *score,
                effort: tier.min(global),
            }
        })
        .collect();

    Plan {
        users,
        requested_effort,
        global_effort: global,
        k: selected.len(),
        candidates: total,
        top_bonus,
        max_profiles,
        selected,
        errors,
    }
}

pub fn plan_json(plan: &Plan) -> Json {
    json!({
        "users": plan.users,
        "requested_effort": plan.requested_effort,
        "global_effort": plan.global_effort.as_str(),
        "k": plan.k,
        "candidates": plan.candidates,
        "top_bonus": plan.top_bonus,
        "max_profiles": plan.max_profiles,
        "selected": plan.selected.iter().map(|e| json!({
            "profile": e.profile, "role": e.role, "skills": e.skills, "keywords": e.keywords,
            "score": e.score, "effort": e.effort.as_str()
        })).collect::<Vec<_>>(),
        "errors": plan.errors,
    })
}

// ------------------------------------------------------------------ prompts and ASK parsing

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max).collect::<String>())
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn role_line(p: &ProfileIndex) -> String {
    let r = one_line(&p.role);
    if r.is_empty() {
        if p.title.is_empty() {
            p.name.clone()
        } else {
            p.title.clone()
        }
    } else {
        r
    }
}

fn role_map(profiles: &[ProfileIndex]) -> Vec<(String, String)> {
    profiles.iter().filter(|p| p.name != "default").map(|p| (p.name.clone(), clip(&role_line(p), 100))).collect()
}

fn effort_instruction(effort: Effort) -> &'static str {
    match effort {
        Effort::High => {
            "Deep answer: show your reasoning, concrete evidence or examples, and say what you are unsure about."
        }
        Effort::Medium => "Solid answer: main reasoning and the key points.",
        Effort::Low => "Short gist: one line or a few bullets, essentials only.",
    }
}

fn group_header(effort: Effort, peer_from: Option<&str>, self_name: &str, roster: &[(String, String)]) -> String {
    let instruction = match peer_from {
        Some(from) => format!("Peer question from {from}. {}", effort_instruction(Effort::High)),
        None => effort_instruction(effort).to_string(),
    };
    let others: Vec<String> = roster.iter().filter(|(n, _)| n != self_name).map(|(n, r)| format!("{n}: {r}")).collect();
    let others = if others.is_empty() { "(none)".to_string() } else { others.join("; ") };
    format!(
        "GROUP EFFORT: {}. {instruction} Answer only the part you know best; be concise at low effort. Other profiles: {others}. If another profile has what you need, end with one line: ASK <profile>: <question>",
        effort.as_str()
    )
}

fn build_prompt(entry: &PlanEntry, question: &str, roster: &[(String, String)]) -> String {
    let header = group_header(entry.effort, None, &entry.profile, roster);
    format!("{header}\n\nQUESTION:\n{question}\n")
}

fn build_peer_prompt(from: &str, question: &str, roster: &[(String, String)], target: &str) -> String {
    let header = group_header(Effort::High, Some(from), target, roster);
    format!("{header}\n\nPEER QUESTION from {from}:\n{question}\n")
}

/// Parse a final `ASK <profile>: <question>` line. Only the last non-empty line counts.
pub fn parse_ask(answer: &str) -> Option<(String, String)> {
    let line = answer.lines().rev().map(|l| l.trim()).find(|l| !l.is_empty())?;
    let line = line.trim_matches('`').trim();
    let line = line.trim_start_matches(['-', '*', '•', ' ']).trim();
    let rest = line.strip_prefix("ASK ")?;
    let (target, question) = rest.split_once(':')?;
    let target = target.trim();
    let question = question.trim();
    if target.is_empty() || target.chars().any(char::is_whitespace) || question.is_empty() {
        return None;
    }
    Some((target.to_string(), question.to_string()))
}

fn build_chair_prompt(question: &str, plan: &Plan, selected: &[SelectedResult]) -> String {
    let mut s = String::new();
    s.push_str("You are the chair (the default master-brain profile) of a group of Hermes profiles that answered one question.\n");
    s.push_str("Synthesize their answers into the single best answer. Credit the profile that supplied each key point. If the answers disagree, say so plainly and do NOT claim consensus. Do not invent facts that no answer supports.\n\n");
    s.push_str(&format!(
        "QUESTION: {question}\nUSERS: {}\nGLOBAL EFFORT: {}\nSELECTED: {} profiles\n\n",
        plan.users,
        plan.global_effort.as_str(),
        selected.len()
    ));
    for r in selected {
        if !r.ok {
            continue;
        }
        s.push_str(&format!(
            "=== PROFILE {} (effort {}, score {}) ===\n{}\n",
            r.profile,
            r.effort.as_str(),
            r.score,
            clip(&r.answer, 6000)
        ));
        for p in &r.peer_findings {
            s.push_str(&format!(
                "  peer finding from {} (hop {}, ok={}): {}\n",
                p.from,
                p.hop,
                p.ok,
                clip(&p.excerpt, 800)
            ));
        }
        s.push('\n');
    }
    s.push_str("Reply with the final answer only.\n");
    s
}

fn merged_report(question: &str, selected: &[SelectedResult], chair: &Chair) -> String {
    let mut s = String::new();
    s.push_str("NO-CHAIR (merged, no consensus claimed)\n");
    s.push_str(&format!("QUESTION: {question}\n"));
    if !chair.error.is_empty() {
        s.push_str(&format!("chair failed: {}\n", chair.error));
    }
    for r in selected {
        let status = if r.ok { format!("ok {}ms", r.ms) } else { format!("failed: {}", r.error) };
        s.push_str(&format!("\n[{} | effort {} | score {} | {}]\n", r.profile, r.effort.as_str(), r.score, status));
        if r.ok {
            s.push_str(&clip(&r.answer, 4000));
            s.push('\n');
        }
        for p in &r.peer_findings {
            let st = if p.ok { format!("ok {}ms", p.ms) } else { format!("failed: {}", p.error) };
            s.push_str(&format!("  peer finding {} -> {} (hop {}, {}): {}\n", p.from, p.to, p.hop, st, p.excerpt));
        }
    }
    s
}

// ------------------------------------------------------------------ result types

#[derive(Debug, Clone)]
pub struct PeerAsk {
    pub from: String,
    pub to: String,
    pub question: String,
    pub ok: bool,
    pub excerpt: String,
    pub hop: u32,
    pub ms: u64,
    pub error: String,
}

#[derive(Debug, Clone)]
pub struct SelectedResult {
    pub profile: String,
    pub role: String,
    pub score: u32,
    pub effort: Effort,
    pub ok: bool,
    pub ms: u64,
    pub answer: String,
    pub error: String,
    pub peer_findings: Vec<PeerAsk>,
}

#[derive(Debug, Clone, Default)]
pub struct Chair {
    pub profile: String,
    pub ok: bool,
    pub ms: u64,
    pub answer: String,
    pub error: String,
}

pub struct GroupAsk {
    pub question: String,
    pub profiles: String,
    pub users: u32,
    pub max_profiles: usize,
    pub effort: EffortFlag,
    pub hermes: String,
    pub timeout: u64,
    pub dry_run: bool,
    pub no_chair: bool,
    pub json: bool,
}

fn call_hermes(bin: &str, profile: &str, prompt: &str, cwd: &Path, timeout: u64) -> (bool, u64, String, String) {
    let started = Instant::now();
    let args = hermes_args(profile, prompt, &[]);
    match run_program(bin, &args, cwd, None, &[], timeout, false) {
        Ok(o) => {
            let ms = started.elapsed().as_millis() as u64;
            if o.ok() {
                (true, ms, o.stdout.trim().to_string(), String::new())
            } else {
                let error = if o.timed_out {
                    format!("timed out after {timeout}s")
                } else {
                    format!("exited {}: {}", o.code, tail_chars(&o.combined(), 400))
                };
                (false, ms, String::new(), error)
            }
        }
        Err(e) => {
            let ms = started.elapsed().as_millis() as u64;
            (false, ms, String::new(), format!("could not run {bin}: {e}"))
        }
    }
}

fn run_peer_asks(
    origin: &str,
    initial_answer: &str,
    profiles: &[ProfileIndex],
    roster: &[(String, String)],
    opts: &GroupAsk,
    cwd: &Path,
) -> (Vec<PeerAsk>, Vec<String>) {
    let mut asks: Vec<PeerAsk> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut current_answer = initial_answer.to_string();
    let mut current_from = origin.to_string();
    let mut hop = 0u32;
    // The origin has already answered, so neither it nor any earlier target may be asked again.
    let mut asked: HashSet<String> = HashSet::new();
    asked.insert(origin.to_string());
    while asks.len() < MAX_PEER_ASKS && hop < MAX_HOPS {
        let Some((target, question)) = parse_ask(&current_answer) else {
            break;
        };
        hop += 1;
        let bad = if target == current_from {
            Some("cannot ask self".to_string())
        } else if asked.contains(&target) {
            Some("already asked".to_string())
        } else if !profiles.iter().any(|p| p.name == target) {
            Some("unknown profile".to_string())
        } else {
            None
        };
        if let Some(error) = bad {
            asks.push(PeerAsk {
                from: current_from.clone(),
                to: target.clone(),
                question,
                ok: false,
                excerpt: String::new(),
                hop,
                ms: 0,
                error: error.clone(),
            });
            errors.push(format!("peer ask {current_from} -> {target}: {error}"));
            break;
        }
        asked.insert(target.clone());
        let prompt = build_peer_prompt(&current_from, &question, roster, &target);
        let (ok, ms, answer, err) = call_hermes(&opts.hermes, &target, &prompt, cwd, opts.timeout);
        let ask = PeerAsk {
            from: current_from.clone(),
            to: target.clone(),
            question,
            ok,
            excerpt: if ok { clip(&answer, 600) } else { String::new() },
            hop,
            ms,
            error: err.clone(),
        };
        asks.push(ask);
        if !ok {
            errors.push(format!("peer ask {current_from} -> {target} failed: {err}"));
            break;
        }
        current_answer = answer;
        current_from = target;
    }
    (asks, errors)
}

fn peer_json(p: &PeerAsk, with_error: bool) -> Json {
    let mut obj = json!({
        "from": p.from,
        "to": p.to,
        "question": p.question,
        "ok": p.ok,
        "excerpt": p.excerpt,
        "hop": p.hop,
        "ms": p.ms,
    });
    if with_error {
        obj["error"] = json!(p.error);
    }
    obj
}

fn selected_json(r: &SelectedResult) -> Json {
    json!({
        "profile": r.profile,
        "role": r.role,
        "score": r.score,
        "effort": r.effort.as_str(),
        "ok": r.ok,
        "ms": r.ms,
        "answer": r.answer,
        "answer_excerpt": clip(&r.answer, 400),
        "error": r.error,
        "peer_findings": r.peer_findings.iter().map(|p| peer_json(p, true)).collect::<Vec<_>>(),
    })
}

fn receipt_json(
    question: &str,
    plan: &Plan,
    selected: &[SelectedResult],
    peer_asks: &[PeerAsk],
    chair: &Chair,
    errors: &[String],
) -> Json {
    json!({
        "question": question,
        "users": plan.users,
        "effort_plan": plan_json(plan),
        "selected": selected.iter().map(|r| json!({
            "profile": r.profile,
            "score": r.score,
            "effort": r.effort.as_str(),
            "ok": r.ok,
            "ms": r.ms,
            "answer_excerpt": clip(&r.answer, 400),
            "peer_findings": r.peer_findings.iter().map(|p| peer_json(p, true)).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "peer_asks": peer_asks.iter().map(|p| peer_json(p, true)).collect::<Vec<_>>(),
        "chair": {"profile": chair.profile, "ok": chair.ok, "ms": chair.ms},
        "errors": errors,
    })
}

// ------------------------------------------------------------------ receipt files

/// UTC timestamp `YYYYMMDDTHHMMSSZ` from Unix seconds (civil date arithmetic, no chrono).
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Write a receipt without ever overwriting: `create_new` + a nonce, then `-1`, `-2` ... on
/// collision.
pub fn write_receipt(dir: &Path, ts: &str, nonce: &str, body: &Json) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let text = format!("{}\n", serde_json::to_string_pretty(body).unwrap_or_else(|_| "{}".into()));
    for attempt in 0..8 {
        let suffix = if attempt == 0 { nonce.to_string() } else { format!("{nonce}-{attempt}") };
        let path = dir.join(format!("{ts}-{suffix}.json"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(text.as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "receipt name collision"))
}

// ------------------------------------------------------------------ rendering and command

fn render_plan(plan: &Plan) -> String {
    let maxp = if plan.max_profiles == 0 { "none".to_string() } else { plan.max_profiles.to_string() };
    let mut s = format!(
        "group plan: users={} global_effort={} ({} requested) k={} selected from {} candidates top_bonus={} max_profiles={}\n",
        plan.users,
        plan.global_effort.as_str(),
        plan.requested_effort,
        plan.k,
        plan.candidates,
        plan.top_bonus,
        maxp
    );
    for e in &plan.selected {
        s.push_str(&format!(
            "  {:<24} score={:<3} effort={:<6} skills={:<3} kw={:<3} {}\n",
            e.profile,
            e.score,
            e.effort.as_str(),
            e.skills,
            e.keywords,
            clip(&one_line(&e.role), 90)
        ));
    }
    if plan.selected.is_empty() {
        s.push_str("  (no profiles selected)\n");
    }
    for e in &plan.errors {
        s.push_str(&format!("  error: {e}\n"));
    }
    s
}

/// Run one `lobby group ask`. Returns the process exit code.
pub fn run_ask(opts: GroupAsk) -> i32 {
    let question = opts.question.trim().to_string();
    if question.is_empty() {
        eprintln!("lobby: --question cannot be empty");
        return 2;
    }
    let hermes = hermes_home();
    let profiles = discover_profiles(&hermes);
    if profiles.is_empty() {
        eprintln!("lobby: no Hermes profiles found under {} (expected profiles/<name>/SOUL.md)", hermes.display());
        return 2;
    }
    let request = parse_profiles_flag(&opts.profiles);
    let plan = build_plan(&profiles, &question, opts.users, &request, opts.effort.to_option(), opts.max_profiles);

    if opts.dry_run {
        let dry = json!({
            "dry_run": true,
            "question": question,
            "users": plan.users,
            "effort_plan": plan_json(&plan),
            "selected": plan.selected.iter().map(|e| json!({
                "profile": e.profile, "role": e.role, "score": e.score, "effort": e.effort.as_str()
            })).collect::<Vec<_>>(),
            "peer_asks": [],
            "chair": null,
            "errors": plan.errors,
            "receipt": null,
        });
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&dry).unwrap_or_else(|_| "{}".to_string()));
        } else {
            print!("{}", render_plan(&plan));
            println!("dry run: no profile calls made");
        }
        return if plan.selected.is_empty() { 2 } else { 0 };
    }

    if plan.selected.is_empty() {
        eprint!("{}", render_plan(&plan));
        eprintln!("lobby: no profiles selected for the group");
        return 2;
    }

    let roster = role_map(&profiles);
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut handles = Vec::new();
    for entry in &plan.selected {
        let prompt = build_prompt(entry, &question, &roster);
        let bin = opts.hermes.clone();
        let profile = entry.profile.clone();
        let timeout = opts.timeout;
        let cwd2 = cwd.clone();
        handles.push(std::thread::spawn(move || call_hermes(&bin, &profile, &prompt, &cwd2, timeout)));
    }

    let mut errors: Vec<String> = plan.errors.clone();
    let mut selected: Vec<SelectedResult> = Vec::new();
    for (entry, h) in plan.selected.iter().zip(handles) {
        let (ok, ms, answer, error) =
            h.join().unwrap_or_else(|_| (false, 0, String::new(), "profile thread panicked".to_string()));
        if !ok {
            errors.push(format!("{}: {}", entry.profile, error));
        }
        selected.push(SelectedResult {
            profile: entry.profile.clone(),
            role: entry.role.clone(),
            score: entry.score,
            effort: entry.effort,
            ok,
            ms,
            answer,
            error,
            peer_findings: Vec::new(),
        });
    }

    let mut peer_asks: Vec<PeerAsk> = Vec::new();
    for item in &mut selected {
        if !item.ok {
            continue;
        }
        let answer = item.answer.clone();
        let origin = item.profile.clone();
        let (asks, errs) = run_peer_asks(&origin, &answer, &profiles, &roster, &opts, &cwd);
        for e in errs {
            errors.push(e);
        }
        item.peer_findings = asks.clone();
        peer_asks.extend(asks);
    }

    let mut chair = Chair::default();
    if !opts.no_chair && profiles.iter().any(|p| p.name == "default") {
        let prompt = build_chair_prompt(&question, &plan, &selected);
        let (ok, ms, answer, error) = call_hermes(&opts.hermes, "default", &prompt, &cwd, opts.timeout);
        if !ok {
            errors.push(format!("chair default: {error}"));
        }
        chair = Chair { profile: "default".to_string(), ok, ms, answer, error };
    }

    let receipt_body = receipt_json(&question, &plan, &selected, &peer_asks, &chair, &errors);
    let receipt_path = write_receipt(&receipts_dir(), &utc_stamp(now_secs()), &random_hex(4), &receipt_body);
    let receipt_str = match &receipt_path {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(e) => {
            eprintln!("lobby: could not write receipt: {e}");
            String::new()
        }
    };

    let any_ok = selected.iter().any(|r| r.ok);
    let mut code = if any_ok { 0 } else { 1 };
    if receipt_path.is_err() {
        code = 1;
    }

    if opts.json {
        let out = json!({
            "dry_run": false,
            "question": question,
            "users": plan.users,
            "effort_plan": plan_json(&plan),
            "selected": selected.iter().map(selected_json).collect::<Vec<_>>(),
            "peer_asks": peer_asks.iter().map(|p| peer_json(p, true)).collect::<Vec<_>>(),
            "chair": {
                "profile": chair.profile,
                "ok": chair.ok,
                "ms": chair.ms,
                "answer": chair.answer,
                "error": chair.error,
            },
            "errors": errors,
            "receipt": if receipt_str.is_empty() { Json::Null } else { json!(receipt_str) },
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string()));
    } else {
        print!("{}", render_plan(&plan));
        for r in &selected {
            let status = if r.ok { format!("ok {}ms", r.ms) } else { format!("failed: {}", r.error) };
            println!("\n=== {} (effort {}, score {}) {} ===", r.profile, r.effort.as_str(), r.score, status);
            if r.ok {
                println!("{}", clip(&r.answer, 6000));
            }
            for p in &r.peer_findings {
                let pst = if p.ok { format!("ok {}ms", p.ms) } else { format!("failed: {}", p.error) };
                println!("  ASK -> {} (hop {}, {}): {}", p.to, p.hop, pst, p.question);
                if p.ok {
                    println!("  peer: {}", clip(&p.excerpt, 600));
                }
            }
        }
        if chair.ok {
            println!("\nCHAIR {} (ok {}ms)\n{}", chair.profile, chair.ms, clip(&chair.answer, 6000));
        } else {
            println!("\n{}", merged_report(&question, &selected, &chair));
        }
        for e in &errors {
            println!("error: {e}");
        }
        if !receipt_str.is_empty() {
            println!("receipt: {receipt_str}");
        }
        println!(
            "group: users={} selected={}/{} global_effort={} chair={}",
            plan.users,
            selected.iter().filter(|r| r.ok).count(),
            selected.len(),
            plan.global_effort.as_str(),
            if chair.ok { "default" } else { "none" }
        );
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(name: &str, desc: &str) -> (String, String) {
        (name.to_string(), desc.to_string())
    }

    fn profile(name: &str, title: &str, role: &str, skills: &[(&str, &str)]) -> ProfileIndex {
        let owned: Vec<(String, String)> = skills.iter().map(|(n, d)| skill(n, d)).collect();
        ProfileIndex::from_parts(name, title, role, role, &owned)
    }

    fn many_profiles(n: usize) -> Vec<ProfileIndex> {
        (0..n).map(|i| profile(&format!("p{i:02}"), "Generalist", "General helper", &[])).collect()
    }

    #[test]
    fn tokenizer_folds_plurals_and_drops_stopwords() {
        assert_eq!(tokenize("Compare Rust and Go for CLIs?"), vec!["compare", "rust", "go", "cli"]);
        assert_eq!(tokenize("The models are using tools"), vec!["model", "tool"]);
        assert!(tokenize("what is it for").is_empty());
        assert_eq!(unique_tokens("rust rust RUST go"), vec!["go", "rust"]);
    }

    #[test]
    fn relevance_weights_role_and_skill_names_and_counts_once() {
        let focused = profile(
            "alpha",
            "Rust Builder",
            "Build Rust CLI tools and review code",
            &[("rust-cli", "Rust command line tools"), ("code-review", "Review code")],
        );
        let writer = profile("beta", "Writer", "Write novels and songs", &[("humanizer", "Strip AI-isms")]);
        let tokens = unique_tokens("Compare Rust and Go for CLIs");
        let fs = focused.score(&tokens);
        let ws = writer.score(&tokens);
        assert!(fs > ws, "focused={fs} writer={ws}");
        assert!(fs >= 4, "focused={fs}");

        // Precedence: a name match beats the same token only in a skill description.
        let named = profile("rust", "Helper", "General helper", &[]);
        let described = profile("delta", "Helper", "General helper", &[("misc", "rust notes")]);
        let t = vec!["rust".to_string()];
        assert!(named.score(&t) > described.score(&t));

        // Many skills that repeat a keyword do not inflate the score: presence per source only.
        let few = profile("few", "Helper", "General helper", &[("a", "rust notes")]);
        let mut many_skills = vec![("a".to_string(), "rust notes".to_string())];
        for i in 0..40 {
            many_skills.push((format!("k{i}"), "rust notes".to_string()));
        }
        let many = ProfileIndex::from_parts("many", "Helper", "General helper", "General helper", &many_skills);
        assert_eq!(many.score(&t), few.score(&t));
    }

    #[test]
    fn effort_scaling_from_active_users() {
        let profiles = many_profiles(30);
        let simple = "What is a fast cache?";
        let complex = "Design and compare a cache";
        let auto = ProfileRequest::Auto;

        let p1 = build_plan(&profiles, simple, 1, &auto, None, 0);
        assert_eq!(p1.users, 1);
        assert_eq!(p1.k, 2);
        assert_eq!(p1.global_effort, Effort::Low);
        assert!(p1.selected.iter().all(|e| e.effort == Effort::Low));

        let p4 = build_plan(&profiles, simple, 4, &auto, None, 0);
        assert_eq!(p4.k, 4);
        assert_eq!(p4.global_effort, Effort::High);
        assert_eq!(p4.selected[0].effort, Effort::High);
        assert_eq!(p4.selected[1].effort, Effort::Medium);
        assert_eq!(p4.selected[2].effort, Effort::Medium);
        assert_eq!(p4.selected[3].effort, Effort::Low);

        let p8 = build_plan(&profiles, simple, 8, &auto, None, 0);
        assert_eq!(p8.k, 5);
        assert_eq!(p8.global_effort, Effort::High);

        let p20 = build_plan(&profiles, simple, 20, &auto, None, 0);
        assert_eq!(p20.k, 6);
        assert_eq!(p20.candidates, 30);

        // The users ceiling caps selection even when the formula asks for more.
        let tiny = many_profiles(30);
        let cap = build_plan(&tiny, simple, 4, &auto, None, 3);
        assert_eq!(cap.k, 3);
        assert_eq!(cap.selected.len(), 3);

        // Explicit --effort caps the per-profile tiers.
        let low = build_plan(&profiles, simple, 8, &auto, Some(Effort::Low), 0);
        assert_eq!(low.global_effort, Effort::Low);
        assert!(low.selected.iter().all(|e| e.effort == Effort::Low));
        let med = build_plan(&profiles, simple, 8, &auto, Some(Effort::Medium), 0);
        assert_eq!(med.selected[0].effort, Effort::Medium);
        assert_eq!(med.selected[1].effort, Effort::Medium);
        assert_eq!(med.selected[3].effort, Effort::Low);

        // Complexity raises the auto global effort one level.
        assert_eq!(auto_global_effort(1, simple), Effort::Low);
        assert_eq!(auto_global_effort(1, complex), Effort::Medium);
        assert_eq!(auto_global_effort(2, simple), Effort::Medium);
        assert_eq!(auto_global_effort(2, complex), Effort::High);
        assert_eq!(auto_global_effort(4, simple), Effort::High);
        assert!(question_complex("Why does this fail?\nAnd when?"));
        assert!(!question_complex(simple));

        // --profiles all selects every responder once users >= profile count.
        let all = ProfileRequest::All;
        let pa = build_plan(&profiles, simple, 40, &all, None, 0);
        assert_eq!(pa.k, 30);
        assert_eq!(pa.selected.len(), 30);

        // Explicit list selects exactly the named profiles; unknown names are recorded.
        let list = ProfileRequest::List(vec!["p03".into(), "p01".into(), "ghost".into(), "p01".into()]);
        let pl = build_plan(&profiles, simple, 1, &list, None, 0);
        assert_eq!(pl.selected.len(), 2);
        assert_eq!(pl.errors, vec!["unknown profile: ghost"]);
    }

    #[test]
    fn ask_line_is_parsed_from_the_final_line() {
        assert_eq!(
            parse_ask("Rust is good.\nASK helper: Which threat model applies?"),
            Some(("helper".into(), "Which threat model applies?".into()))
        );
        assert_eq!(parse_ask("answer only, no ask"), None);
        assert_eq!(parse_ask("ASK helper: q\nmore prose after"), None);
        assert_eq!(parse_ask("```ASK helper: q```"), Some(("helper".into(), "q".into())));
        assert_eq!(parse_ask("ASK helper:"), None);
        assert_eq!(parse_ask("ASK : no target"), None);
        assert_eq!(parse_ask("ASK two words: q"), None);
    }

    #[test]
    fn soul_role_and_skill_frontmatter_are_parsed() {
        let soul = "# Soul\n\n## Role — Alpha Builder (alpha)\n\nYou are the Alpha Builder agent. Build Rust CLI tools and review code.\n\n### What this agent is for\n- Build Rust CLI tools.\n- Owns command line work.\n\n### How this role works\n- Generic boilerplate that must not be indexed.\n";
        let (title, summary, full) = parse_soul_role(soul).expect("role");
        assert_eq!(title, "Alpha Builder");
        assert!(summary.starts_with("Build Rust CLI tools"), "{summary}");
        assert!(full.contains("Owns command line work"));
        assert!(!full.contains("boilerplate"));

        let (name, desc) =
            parse_frontmatter("---\nname: demo-skill\ndescription: \"Use when testing the group.\"\n---\n\n# body\n");
        assert_eq!(name.as_deref(), Some("demo-skill"));
        assert_eq!(desc.as_deref(), Some("Use when testing the group."));
        assert_eq!(parse_frontmatter("no frontmatter"), (None, None));
    }

    #[test]
    fn discovery_reads_roles_skills_and_skips_hidden_and_deep_folders() {
        let nanos = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("lobby-group-unit-{}-{nanos}", std::process::id()));
        let hermes = root.join(".hermes");
        let mk = |p: &Path| std::fs::create_dir_all(p).unwrap();
        let alpha = hermes.join("profiles/alpha");
        mk(&alpha.join("skills/dev/rust-cli"));
        mk(&alpha.join("skills/.dupes/old"));
        mk(&alpha.join("skills/a/b/c/d/e/f/g"));
        std::fs::write(
            alpha.join("SOUL.md"),
            "## Role — Alpha Builder (alpha)\n\nYou are the Alpha Builder agent. Build Rust CLI tools.\n\n### What this agent is for\n- Build Rust CLI tools.\n",
        )
        .unwrap();
        std::fs::write(
            alpha.join("skills/dev/rust-cli/SKILL.md"),
            "---\nname: rust-cli\ndescription: \"Rust command line tools\"\n---\n# body\n",
        )
        .unwrap();
        std::fs::write(
            alpha.join("skills/.dupes/old/SKILL.md"),
            "---\nname: hidden-skill\ndescription: \"hidden\"\n---\n",
        )
        .unwrap();
        std::fs::write(
            alpha.join("skills/a/b/c/d/e/f/g/SKILL.md"),
            "---\nname: too-deep\ndescription: \"deep\"\n---\n",
        )
        .unwrap();
        mk(&hermes.join("profiles/.hidden"));
        std::fs::write(hermes.join("profiles/.hidden/SOUL.md"), "## Role — Nope (hidden)\n").unwrap();
        std::fs::write(hermes.join("SOUL.md"), "# Default soul\n").unwrap();

        let profiles = discover_profiles(&hermes);
        let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "default"]);
        let a = &profiles[0];
        assert_eq!(a.title, "Alpha Builder");
        assert!(a.role.starts_with("Build Rust CLI tools"), "{}", a.role);
        assert_eq!(a.skills, vec!["rust-cli"]);
        assert!(a.keywords.iter().any(|k| k == "rust"));
        assert!(!a.keywords.iter().any(|k| k == "hidden"));
        assert!(!a.keywords.iter().any(|k| k == "deep"));
        let d = &profiles[1];
        assert_eq!(d.role, "Master brain: default profile with every skill.");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn receipts_never_overwrite_and_json_has_contract_fields() {
        assert_eq!(utc_stamp(0), "19700101T000000Z");
        assert_eq!(utc_stamp(1_700_000_000), "20231114T221320Z");

        let nanos = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("lobby-group-receipt-{}-{nanos}", std::process::id()));
        let body = receipt_json(
            "Why?",
            &Plan {
                users: 1,
                requested_effort: "auto".into(),
                global_effort: Effort::Medium,
                k: 1,
                candidates: 1,
                top_bonus: 0,
                max_profiles: 0,
                selected: vec![PlanEntry {
                    profile: "alpha".into(),
                    role: "builder".into(),
                    skills: 1,
                    keywords: 2,
                    score: 3,
                    effort: Effort::Medium,
                }],
                errors: vec![],
            },
            &[SelectedResult {
                profile: "alpha".into(),
                role: "builder".into(),
                score: 3,
                effort: Effort::Medium,
                ok: true,
                ms: 12,
                answer: "x".repeat(900),
                error: String::new(),
                peer_findings: vec![PeerAsk {
                    from: "alpha".into(),
                    to: "helper".into(),
                    question: "q?".into(),
                    ok: true,
                    excerpt: "found".into(),
                    hop: 1,
                    ms: 5,
                    error: String::new(),
                }],
            }],
            &[PeerAsk {
                from: "alpha".into(),
                to: "helper".into(),
                question: "q?".into(),
                ok: true,
                excerpt: "found".into(),
                hop: 1,
                ms: 5,
                error: String::new(),
            }],
            &Chair { profile: "default".into(), ok: true, ms: 40, answer: "s".into(), error: String::new() },
            &[],
        );
        assert_eq!(body["question"], "Why?");
        assert_eq!(body["users"], 1);
        assert_eq!(body["effort_plan"]["global_effort"], "medium");
        assert_eq!(body["selected"][0]["profile"], "alpha");
        assert_eq!(body["selected"][0]["effort"], "medium");
        assert!(body["selected"][0]["answer_excerpt"].as_str().unwrap().chars().count() <= 403);
        assert_eq!(body["selected"][0]["peer_findings"][0]["to"], "helper");
        assert_eq!(body["peer_asks"][0]["from"], "alpha");
        assert_eq!(body["chair"], json!({"profile": "default", "ok": true, "ms": 40}));
        assert_eq!(body["errors"], json!([]));

        let p1 = write_receipt(&dir, "20261218T010203Z", "abcd", &body).unwrap();
        let p2 = write_receipt(&dir, "20261218T010203Z", "abcd", &body).unwrap();
        assert_ne!(p1, p2, "second receipt must not overwrite the first");
        assert!(p1.exists() && p2.exists());
        let read: Json = serde_json::from_str(&std::fs::read_to_string(&p1).unwrap()).unwrap();
        assert_eq!(read["selected"][0]["profile"], "alpha");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
