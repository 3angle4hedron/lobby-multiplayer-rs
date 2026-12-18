//! Build rules + scope gate for the multiplayer board.
//!
//! The hub (`lobby-hub-rs`) owns the canonical brief/rules contract; the board stores the same
//! rules JSON (pushed by the host/plugin via `PUT /api/rules`) and gates task creation, claims
//! and planner/brain output against them. Out-of-scope work is blocked, never claimed, and can be
//! explained through `POST /api/explain`; an explanation is recorded and accepted only if it
//! ties the proposal to an in-scope rule or artifact.

use serde_json::{json, Map, Value as Json};

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "this", "that", "from", "into", "are", "was", "were", "you", "your", "our", "all",
    "any", "can", "will", "should", "must", "have", "has", "had", "but", "not", "only", "also", "its", "their", "them",
    "there", "then", "than", "when", "where", "what", "which", "who", "how", "why", "use", "using", "new", "make",
    "add", "get", "set", "put", "one", "two", "via", "per", "out", "off", "about", "work", "build", "thing", "same",
    "other", "each", "every", "keep", "need", "needs", "does", "did", "done", "just", "like", "more", "most", "some",
    "such", "over", "under", "between", "within", "without",
];

fn push_unique(out: &mut Vec<String>, s: &str) {
    let t = s.trim();
    if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(t)) {
        out.push(t.to_string());
    }
}

fn strings(v: &Json) -> Vec<String> {
    match v {
        Json::String(s) => s
            .lines()
            .map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
        Json::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str())
            .map(|s| s.trim().trim_start_matches(['-', '*', '•']).trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn field_strings(v: &Json, keys: &[&str]) -> Vec<String> {
    keys.iter().find_map(|k| v.get(*k)).map(strings).unwrap_or_default()
}

fn looks_negative(s: &str) -> bool {
    let t = s.trim().to_ascii_lowercase();
    [
        "no ",
        "not ",
        "do not",
        "don't",
        "never ",
        "out of scope",
        "exclude",
        "without ",
        "avoid ",
        "forbid",
        "must not",
        "off limits",
        "prohibited",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

fn looks_positive_constraint(s: &str) -> bool {
    let t = s.trim().to_ascii_lowercase();
    ["must ", "use ", "keep ", "only ", "follow ", "write ", "prefer ", "always "].iter().any(|p| t.starts_with(p))
}

fn looks_ownership(s: &str) -> bool {
    let t = s.to_ascii_lowercase();
    t.contains(" touches ") || t.contains(" owns ") || t.contains("owner:") || t.contains("->")
}

fn path_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '"' | '\'' | '`')) {
        let t = raw.trim_matches(|c: char| matches!(c, '.' | ':' | '!' | '?'));
        if t.len() < 3 {
            continue;
        }
        let has_sep = t.contains('/') || (t.contains('.') && !t.starts_with('.') && !t.ends_with('.'));
        if has_sep && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '*')) {
            push_unique(&mut out, t);
        }
    }
    out
}

type BriefParts = (String, Vec<String>, Vec<String>, Vec<String>);

fn parse_brief(v: &Json) -> Result<BriefParts, String> {
    if !v.is_object() {
        return Err("brief must be a JSON object".into());
    }
    let mut goal = v.get("goal").or_else(|| v.get("title")).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let mut deliverables = field_strings(v, &["deliverables", "deliverable"]);
    let mut constraints = field_strings(v, &["constraints", "constraint"]);
    let ownership = field_strings(v, &["ownership", "who_touches_what", "who"]);
    let text = ["text", "brief", "body"]
        .iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_str()).map(str::to_string))
        .unwrap_or_default();
    if !text.trim().is_empty() {
        let mut lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        if goal.is_empty() && !lines.is_empty() {
            goal = lines.remove(0).trim_start_matches(['#', '-', '*', ' ']).trim().to_string();
        }
        for line in lines {
            let is_bullet = line.starts_with('-') || line.starts_with('*') || line.starts_with('•');
            let clean = line.trim_start_matches(['-', '*', '•', ' ']).trim().to_string();
            if clean.is_empty() {
                continue;
            }
            if looks_negative(&clean) || looks_positive_constraint(&clean) {
                push_unique(&mut constraints, &clean);
            } else if is_bullet || deliverables.is_empty() {
                push_unique(&mut deliverables, &clean);
            } else {
                push_unique(&mut constraints, &clean);
            }
        }
    }
    if goal.is_empty() && deliverables.is_empty() && constraints.is_empty() && text.trim().is_empty() {
        return Err("brief needs a goal, deliverables or text".into());
    }
    Ok((goal, deliverables, constraints, ownership))
}

fn compile_rules(goal: &str, deliverables: &[String], constraints: &[String], ownership: &[String], ts: f64) -> Json {
    let mut in_scope = Vec::new();
    for d in deliverables {
        push_unique(&mut in_scope, d);
    }
    if in_scope.is_empty() && !goal.is_empty() {
        push_unique(&mut in_scope, goal);
    }
    let mut out_of_scope = Vec::new();
    let mut conventions: Vec<String> = vec![
        "Every task spec must name the in_scope rule it implements".into(),
        "Edit only repo-relative paths listed in the task's touches".into(),
        "Do not touch files owned by another active task".into(),
    ];
    for c in constraints {
        if looks_negative(c) {
            push_unique(&mut out_of_scope, c);
        } else {
            push_unique(&mut conventions, c);
        }
    }
    push_unique(&mut out_of_scope, "Unrelated work outside the deliverables and constraints");
    push_unique(&mut out_of_scope, "Anything not listed under in_scope or artifacts");

    let mut artifacts = Vec::new();
    for d in deliverables {
        push_unique(&mut artifacts, d);
    }
    let mut all_text = format!("{} {}", goal, deliverables.join(" "));
    for c in constraints {
        all_text.push(' ');
        all_text.push_str(c);
    }
    for p in path_tokens(&all_text) {
        push_unique(&mut artifacts, &p);
    }
    if artifacts.is_empty() {
        push_unique(&mut artifacts, "whatever the in_scope rules require");
    }

    let mut definition_of_done = Vec::new();
    for d in deliverables {
        push_unique(&mut definition_of_done, &format!("{d}: present, working and verified by the repo's tests"));
    }
    if definition_of_done.is_empty() {
        push_unique(&mut definition_of_done, &format!("{goal}: built, working and verified"));
    }
    push_unique(&mut definition_of_done, "The lobby verify command passes on main");
    for c in constraints {
        let l = c.to_ascii_lowercase();
        if l.contains("verif") || l.contains("test") {
            push_unique(&mut definition_of_done, c);
        }
    }

    let mut own = Vec::new();
    for o in ownership {
        push_unique(&mut own, o);
    }
    for c in constraints {
        if looks_ownership(c) {
            push_unique(&mut own, c);
        }
    }
    if own.is_empty() {
        push_unique(&mut own, "all participants: only the files listed in their claimed task's touches; nothing else");
    }

    json!({
        "goal": goal,
        "in_scope": in_scope,
        "out_of_scope": out_of_scope,
        "artifacts": artifacts,
        "definition_of_done": definition_of_done,
        "conventions": conventions,
        "ownership": own,
        "source": "brief",
        "updated_unix": ts,
    })
}

/// Parse `PUT /api/rules` input: explicit rules, wrapped in `{"rules": ...}`, or a brief that is
/// compiled into rules.
pub fn parse_rules(v: &Json, ts: f64) -> Result<Json, String> {
    let obj = v.get("rules").unwrap_or(v);
    if !obj.is_object() {
        return Err("rules body must be a JSON object".into());
    }
    let has_rules = ["in_scope", "inScope", "scope", "artifacts", "out_of_scope"].iter().any(|k| obj.get(*k).is_some());
    if !has_rules {
        let (goal, deliv, cons, own) = parse_brief(obj)?;
        return Ok(compile_rules(&goal, &deliv, &cons, &own, ts));
    }
    let rules = json!({
        "goal": obj.get("goal").and_then(|x| x.as_str()).unwrap_or("").trim(),
        "in_scope": field_strings(obj, &["in_scope", "inScope", "scope"]),
        "out_of_scope": field_strings(obj, &["out_of_scope", "outOfScope"]),
        "artifacts": field_strings(obj, &["artifacts", "artefacts"]),
        "definition_of_done": field_strings(obj, &["definition_of_done", "definitionOfDone", "done"]),
        "conventions": field_strings(obj, &["conventions", "rules"]),
        "ownership": field_strings(obj, &["ownership", "who_touches_what", "owners"]),
        "source": obj.get("source").and_then(|x| x.as_str()).unwrap_or("explicit"),
        "updated_unix": ts,
    });
    if field_strings(&rules, &["in_scope"]).is_empty() && field_strings(&rules, &["artifacts"]).is_empty() {
        return Err("rules need at least one of: goal, in_scope, artifacts".into());
    }
    Ok(rules)
}

/// Build rules + brief from `PUT /api/rules` when the body is brief-shaped; explicit rules pass
/// through unchanged.
pub fn rules_from_body(v: &Json, ts: f64) -> Result<Json, String> {
    parse_rules(v, ts)
}

fn normalize_phrase(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        if cur.len() >= 3 {
            let t = std::mem::take(cur);
            if !STOPWORDS.contains(&t.as_str()) {
                out.push(t);
            }
        } else {
            cur.clear();
        }
    };
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            cur.push(ch.to_ascii_lowercase());
        } else {
            flush(&mut cur, &mut out);
        }
    }
    flush(&mut cur, &mut out);
    out.sort();
    out.dedup();
    out
}

fn arr(rules: &Json, key: &str) -> Vec<String> {
    rules
        .get(key)
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn corpus(rules: &Json) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |s: &str| {
        for t in tokens(s) {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    };
    if let Some(g) = rules.get("goal").and_then(|x| x.as_str()) {
        add(g);
    }
    for key in ["in_scope", "artifacts", "ownership", "definition_of_done"] {
        for x in arr(rules, key) {
            add(&x);
        }
    }
    out
}

fn is_generic_out(s: &str) -> bool {
    let t = s.to_ascii_lowercase();
    t.contains("anything not listed") || t.contains("unrelated work outside") || t.trim().is_empty()
}

fn matches_rule(text_norm: &str, text_tokens: &[String], rule: &str) -> bool {
    let rn = normalize_phrase(rule);
    if rn.len() >= 4 && text_norm.contains(&rn) {
        return true;
    }
    let rt = tokens(rule);
    if rt.is_empty() {
        return false;
    }
    if rt.len() >= 2 {
        rt.iter().all(|t| text_tokens.iter().any(|x| x == t))
    } else {
        let t = &rt[0];
        t.len() >= 4 && text_tokens.iter().any(|x| x == t)
    }
}

fn strip_negative_prefix(rule: &str) -> String {
    let t = rule.trim().to_ascii_lowercase();
    for p in [
        "must not ",
        "out of scope:",
        "out of scope ",
        "do not ",
        "don't ",
        "never ",
        "without ",
        "exclude ",
        "avoid ",
        "forbid ",
        "prohibited: ",
        "off limits: ",
        "no ",
        "not ",
    ] {
        if let Some(rest) = t.strip_prefix(p) {
            return rest.trim().to_string();
        }
    }
    t
}

fn matches_out_rule(text_norm: &str, text_tokens: &[String], rule: &str) -> bool {
    if matches_rule(text_norm, text_tokens, rule) {
        return true;
    }
    let body = strip_negative_prefix(rule);
    for alt in body.split(" or ").flat_map(|a| a.split('/')) {
        let alt = alt.trim();
        if !alt.is_empty() && matches_rule(text_norm, text_tokens, alt) {
            return true;
        }
    }
    false
}

fn hit_refs(text: &str, refs: &[String]) -> Vec<String> {
    let norm = normalize_phrase(text);
    let toks = tokens(text);
    let mut hits = Vec::new();
    for r in refs {
        if matches_rule(&norm, &toks, r) {
            push_unique(&mut hits, r);
        }
    }
    hits
}

fn hit_out(text: &str, rules: &Json) -> Vec<String> {
    let norm = normalize_phrase(text);
    let toks = tokens(text);
    let mut hits = Vec::new();
    for r in arr(rules, "out_of_scope") {
        if !is_generic_out(&r) && matches_out_rule(&norm, &toks, &r) {
            push_unique(&mut hits, &r);
        }
    }
    hits
}

/// Scope gate check. Returns `{verdict, reason, recorded, accepted, matched}`.
pub fn check_scope(rules: Option<&Json>, proposal: &str, rationale: Option<&str>) -> Json {
    let proposal = proposal.trim();
    let rationale_text = rationale.unwrap_or("").trim();
    let has_rationale = !rationale_text.is_empty();
    let make = |verdict: &str, reason: String, recorded: bool, matched: Vec<String>| {
        json!({
            "verdict": verdict,
            "reason": reason,
            "recorded": recorded,
            "accepted": verdict == "in_scope",
            "matched": matched,
        })
    };
    if proposal.is_empty() {
        return make("out_of_scope", "proposal is required".into(), has_rationale, vec![]);
    }
    let Some(rules) = rules else {
        return make(
            "out_of_scope",
            "no build rules published on this board yet — the host must PUT /api/rules first".into(),
            has_rationale,
            vec![],
        );
    };
    let mut refs: Vec<String> = Vec::new();
    for x in arr(rules, "in_scope") {
        push_unique(&mut refs, &x);
    }
    for x in arr(rules, "artifacts") {
        push_unique(&mut refs, &x);
    }
    if let Some(g) = rules.get("goal").and_then(|x| x.as_str()) {
        push_unique(&mut refs, g);
    }
    let in_corpus = corpus(rules);
    let toks = tokens(proposal);
    let hard_out = hit_out(proposal, rules);
    let phrase = hit_refs(proposal, &refs);
    let token_hits: Vec<String> = in_corpus.iter().filter(|t| toks.iter().any(|x| x == *t)).cloned().collect();
    let in_match: Vec<String> = if !phrase.is_empty() {
        phrase
    } else if !token_hits.is_empty() {
        vec![token_hits[0].clone()]
    } else {
        vec![]
    };

    if !hard_out.is_empty() {
        let reason = if has_rationale {
            format!(
                "out of scope: proposal matches prohibited rule '{}' — an explanation cannot override an explicit out_of_scope rule",
                hard_out[0]
            )
        } else {
            format!("out of scope: proposal matches prohibited rule '{}'", hard_out[0])
        };
        return make("out_of_scope", reason, has_rationale, hard_out);
    }
    if in_match.is_empty() {
        if !has_rationale {
            let target = rules
                .get("goal")
                .and_then(|x| x.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("the build rules");
            return make(
                "needs_explanation",
                format!("out of scope: proposal does not match any in_scope rule or artifact of '{target}' — explain how it relates to the build (send rationale)"),
                false,
                vec![],
            );
        }
        let r_phrase = hit_refs(rationale_text, &refs);
        let r_toks = tokens(rationale_text);
        let r_tokens: Vec<String> = in_corpus.iter().filter(|t| r_toks.iter().any(|x| x == *t)).cloned().collect();
        let r_out = hit_out(rationale_text, rules);
        let long_enough = rationale_text.chars().count() >= 12;
        let links = !r_phrase.is_empty() || !r_tokens.is_empty();
        let explains = links && long_enough && (r_out.is_empty() || !r_tokens.is_empty());
        if explains {
            let matched = if !r_phrase.is_empty() { r_phrase } else { vec![r_tokens[0].clone()] };
            return make(
                "in_scope",
                format!("accepted with explanation: rationale ties the proposal to rule '{}' (recorded)", matched[0]),
                true,
                matched,
            );
        }
        let why = if !long_enough {
            "explanation is too short to check against the rules"
        } else {
            "explanation does not cite any in_scope rule, artifact or definition-of-done item"
        };
        return make(
            "out_of_scope",
            format!("rejected: {why} — explanation recorded, proposal rejected again"),
            true,
            vec![],
        );
    }
    if has_rationale {
        return make(
            "in_scope",
            format!("in scope: matches rule '{}' (rationale recorded)", in_match[0]),
            true,
            in_match,
        );
    }
    make("in_scope", format!("in scope: matches rule '{}'", in_match[0]), false, in_match)
}

/// Compact rules prompt block for planner / brain / worker prompts.
pub fn rules_prompt_block(rules: Option<&Json>) -> String {
    let Some(r) = rules else { return String::new() };
    let mut s =
        String::from("BUILD RULES (scope gate — everyone works on this same build; unrelated work is rejected):\n");
    if let Some(g) = r.get("goal").and_then(|x| x.as_str()).filter(|g| !g.trim().is_empty()) {
        s.push_str(&format!("RULE GOAL: {g}\n"));
    }
    for (label, key) in [
        ("IN SCOPE", "in_scope"),
        ("OUT OF SCOPE", "out_of_scope"),
        ("ARTIFACTS", "artifacts"),
        ("DEFINITION OF DONE", "definition_of_done"),
        ("CONVENTIONS", "conventions"),
        ("WHO TOUCHES WHAT", "ownership"),
    ] {
        let xs = arr(r, key);
        if !xs.is_empty() {
            s.push_str(&format!("{label}:\n"));
            for x in xs {
                s.push_str(&format!("- {x}\n"));
            }
        }
    }
    s.push_str("SCOPE GATE: every task spec must name the in_scope rule it implements; out-of-scope tasks are blocked and must be explained through /api/explain.\n");
    s
}

/// Join an array/list of strings into a JSON array (helper for callers).
pub fn string_vec(v: Option<&Json>) -> Vec<String> {
    match v {
        Some(x) => strings(x),
        None => Vec::new(),
    }
}

/// Map of rules fields to counts for a status display.
pub fn rules_summary(rules: &Json) -> Json {
    let mut m = Map::new();
    for k in ["in_scope", "out_of_scope", "artifacts", "definition_of_done", "conventions", "ownership"] {
        m.insert(k.to_string(), json!(arr(rules, k).len()));
    }
    Json::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rules() -> Json {
        let brief = json!({
            "goal": "Build a lobby scope gate",
            "deliverables": ["PUT /api/rules on the board", "claims gated by the rules"],
            "constraints": ["No telemetry or analytics", "writer touches crates/lobby-http/src/lib.rs"]
        });
        parse_rules(&brief, 1.0).unwrap()
    }

    #[test]
    fn brief_body_compiles_rules() {
        let r = sample_rules();
        assert_eq!(r["source"], "brief");
        assert_eq!(arr(&r, "in_scope").len(), 2);
        assert!(arr(&r, "out_of_scope").iter().any(|x| x.contains("No telemetry")));
        assert!(!arr(&r, "artifacts").is_empty());
        assert!(!arr(&r, "definition_of_done").is_empty());
        assert!(arr(&r, "ownership").iter().any(|x| x.contains("crates/lobby-http/src/lib.rs")));
    }

    #[test]
    fn scope_gate_flow() {
        let r = sample_rules();
        let ok = check_scope(Some(&r), "Add PUT /api/rules route", None);
        assert_eq!(ok["verdict"], "in_scope");
        assert_eq!(ok["recorded"], false);

        let ask = check_scope(Some(&r), "Add a weather widget", None);
        assert_eq!(ask["verdict"], "needs_explanation");
        assert!(ask["reason"].as_str().unwrap().contains("explain"));

        let bad = check_scope(Some(&r), "Add a weather widget", Some("it relates, ok"));
        assert_eq!(bad["verdict"], "out_of_scope");
        assert_eq!(bad["recorded"], true);

        let good = check_scope(
            Some(&r),
            "Add a weather widget",
            Some("It is needed by the claims gated by the rules deliverable tests"),
        );
        assert_eq!(good["verdict"], "in_scope");
        assert_eq!(good["recorded"], true);

        let hard = check_scope(Some(&r), "add telemetry", Some("telemetry supports the rules endpoint"));
        assert_eq!(hard["verdict"], "out_of_scope");
    }

    #[test]
    fn explicit_rules_pass_through() {
        let v = json!({"in_scope": ["only x"], "out_of_scope": ["No y"], "goal": "g"});
        let r = parse_rules(&v, 2.0).unwrap();
        assert_eq!(r["source"], "explicit");
        assert_eq!(arr(&r, "in_scope"), vec!["only x"]);
    }

    #[test]
    fn prompt_block_lists_rules() {
        let block = rules_prompt_block(Some(&sample_rules()));
        assert!(block.contains("IN SCOPE"));
        assert!(block.contains("OUT OF SCOPE"));
        assert!(block.contains("WHO TOUCHES WHAT"));
    }
}
