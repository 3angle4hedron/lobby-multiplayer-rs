//! Task rules from `lobby.py` (lines 181–262): which paths a task touches, when two tasks
//! overlap, which repo paths a touches list fails to cover.
//!
//! Faithful to the Python, including posixpath.normpath's odd corners (two leading slashes kept,
//! three collapsed) and fnmatch's `*` matching `/`. Case folding is `to_lowercase()`: identical to
//! Python's `casefold()` for ASCII paths, which is what the golden vectors pin.

/// Everything before the first wildcard character (`*`, `?`, `[`).
pub fn touch_base(p: &str) -> &str {
    match p.find(['*', '?', '[']) {
        Some(i) => &p[..i],
        None => p,
    }
}

/// Python `posixpath.normpath` for `/`-separated paths.
pub fn posix_normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let mut initial: usize = usize::from(path.starts_with('/'));
    // POSIX allows one or two leading slashes, three or more count as one.
    if path.starts_with("//") && !path.starts_with("///") {
        initial = 2;
    }
    let mut comps: Vec<&str> = Vec::new();
    for comp in path.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp != ".." || (initial == 0 && comps.is_empty()) || comps.last() == Some(&"..") {
            comps.push(comp);
        } else if !comps.is_empty() {
            comps.pop();
        }
    }
    let mut out = String::new();
    for _ in 0..initial {
        out.push('/');
    }
    out.push_str(&comps.join("/"));
    if out.is_empty() {
        ".".to_string()
    } else {
        out
    }
}

/// Canonical form of one touch entry; wildcards kept, literal part normalised.
///
/// `./src//a.py`, `src/./a.py` and `src/x/../a.py` all mean `src/a.py`. A path that is absolute
/// or escapes the repo is left as written so it never aliases a repo file.
pub fn norm_touch(p: &str) -> String {
    let p: String = p.trim().replace('\\', "/");
    if p.is_empty() || p == "." || p == "./" || p == "/" {
        return "*".to_string();
    }
    let i = p.find(['*', '?', '[']).unwrap_or(p.len());
    let base = &p[..i];
    let pat = &p[i..];
    if base.is_empty() {
        return pat.to_string();
    }
    let nb_raw = posix_normpath(base);
    let trailing = base.ends_with('/') && nb_raw != "/" && nb_raw != "." && !nb_raw.ends_with('/');
    let mut nb = if nb_raw == "." { String::new() } else { nb_raw };
    if trailing && !nb.is_empty() {
        nb.push('/');
    }
    nb.push_str(pat);
    nb
}

#[derive(Debug, Clone)]
enum Tok {
    Star,
    Any,
    Lit(char),
    Class {
        neg: bool,
        ranges: Vec<(char, char)>,
    },
}

fn compile(pat: &str) -> Vec<Tok> {
    let cs: Vec<char> = pat.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        match cs[i] {
            '*' => {
                if !matches!(out.last(), Some(Tok::Star)) {
                    out.push(Tok::Star);
                }
                i += 1;
            }
            '?' => {
                out.push(Tok::Any);
                i += 1;
            }
            '[' => {
                let mut j = i + 1;
                if j < cs.len() && cs[j] == '!' {
                    j += 1;
                }
                if j < cs.len() && cs[j] == ']' {
                    j += 1;
                }
                while j < cs.len() && cs[j] != ']' {
                    j += 1;
                }
                if j >= cs.len() {
                    out.push(Tok::Lit('['));
                    i += 1;
                } else {
                    let mut k = i + 1;
                    let mut neg = false;
                    if cs[k] == '!' {
                        neg = true;
                        k += 1;
                    }
                    let mut ranges = Vec::new();
                    while k < j {
                        if k + 2 < j && cs[k + 1] == '-' {
                            ranges.push((cs[k], cs[k + 2]));
                            k += 3;
                        } else {
                            ranges.push((cs[k], cs[k]));
                            k += 1;
                        }
                    }
                    out.push(Tok::Class { neg, ranges });
                    i = j + 1;
                }
            }
            c => {
                out.push(Tok::Lit(c));
                i += 1;
            }
        }
    }
    out
}

fn glob_match(name: &str, toks: &[Tok]) -> bool {
    let n: Vec<char> = name.chars().collect();
    let mut ni = 0usize;
    let mut pi = 0usize;
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < toks.len() {
            if let Tok::Star = &toks[pi] {
                star = Some((pi + 1, ni));
                pi += 1;
                continue;
            }
            let matched = match &toks[pi] {
                Tok::Star => unreachable!(),
                Tok::Any => true,
                Tok::Lit(c) => *c == n[ni],
                Tok::Class { neg, ranges } => {
                    let hit = ranges.iter().any(|(lo, hi)| *lo <= n[ni] && n[ni] <= *hi);
                    hit != *neg
                }
            };
            if matched {
                pi += 1;
                ni += 1;
                continue;
            }
        }
        if let Some((sp, sn)) = star {
            pi = sp;
            ni = sn + 1;
            star = Some((sp, sn + 1));
            continue;
        }
        return false;
    }
    while pi < toks.len() && matches!(toks[pi], Tok::Star) {
        pi += 1;
    }
    pi == toks.len()
}

/// Python `fnmatch.fnmatch` for a `/`-separated name (case already folded by the caller):
/// `*` matches anything including `/`, `?` one character, `[seq]`/`[!seq]` a set or range.
pub fn fnmatch(name: &str, pat: &str) -> bool {
    glob_match(name, &compile(pat))
}

/// True when two touch entries can write the same file. Conservative.
pub fn touches_overlap(a: &str, b: &str) -> bool {
    let a = norm_touch(a).to_lowercase();
    let b = norm_touch(b).to_lowercase();
    if a == "*" || b == "*" {
        return true;
    }
    if a.starts_with('/') || b.starts_with('/') || a.starts_with("..") || b.starts_with("..") {
        return a == b;
    }
    if fnmatch(&a, &b) || fnmatch(&b, &a) {
        return true;
    }
    let da = touch_base(&a).trim_end_matches('/').to_string();
    let db = touch_base(&b).trim_end_matches('/').to_string();
    if da.is_empty() || db.is_empty() {
        return true;
    }
    if da == db {
        return true;
    }
    da.starts_with(&format!("{db}/")) || db.starts_with(&format!("{da}/"))
}

const JUNK_DIRS: &[&str] = &[
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".git",
    "node_modules",
    ".ipynb_checkpoints",
    ".tox",
    ".eggs",
];
const JUNK_SUFFIX: &[&str] = &[".pyc", ".pyo", ".class", "/.ds_store"];

/// Generated build junk (bytecode caches, node_modules) is not a source change.
///
/// An accept command that imports a module leaves `__pycache__` behind in the worktree; that
/// must not be read as the worker editing somebody else's files.
pub fn is_junk(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_lowercase();
    let p = format!("/{}", lower.trim_start_matches('/'));
    if p.split('/')
        .any(|part| JUNK_DIRS.contains(&part) || part.ends_with(".egg-info"))
    {
        return true;
    }
    JUNK_SUFFIX.iter().any(|s| p.ends_with(s))
}

/// Repo-relative paths (from git) a task's touches list does not own.
pub fn touches_cover(touches: &[String], paths: &[String]) -> Vec<String> {
    let star = ["*".to_string()];
    let t: &[String] = if touches.is_empty() { &star } else { touches };
    paths
        .iter()
        .filter(|p| !is_junk(p) && !t.iter().any(|x| touches_overlap(p, x)))
        .cloned()
        .collect()
}

/// True when any entry of `touches_a` overlaps any entry of `touches_b`.
pub fn task_conflicts(touches_a: &[String], touches_b: &[String]) -> bool {
    touches_a
        .iter()
        .any(|x| touches_b.iter().any(|y| touches_overlap(x, y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norm_touch_collapses_dot_segments() {
        assert_eq!(norm_touch("./src//a.py"), "src/a.py");
        assert_eq!(norm_touch("src/./a.py"), "src/a.py");
        assert_eq!(norm_touch("src/x/../a.py"), "src/a.py");
        assert_eq!(norm_touch(""), "*");
        assert_eq!(norm_touch("src/*.py"), "src/*.py");
    }

    #[test]
    fn overlap_is_conservative() {
        assert!(touches_overlap("src/*.py", "src/a.py"));
        assert!(touches_overlap("src/a.py", "src/*.py"));
        assert!(!touches_overlap("src/a.py", "src/b.py"));
        assert!(!touches_overlap("src/*.py", "docs/a.md"));
        assert!(touches_overlap("src/a.py", "src/a.py"));
    }

    #[test]
    fn junk_is_not_a_source_change() {
        assert!(is_junk("src/__pycache__/a.pyc"));
        assert!(is_junk("node_modules/x/y.js"));
        assert!(!is_junk("src/a.py"));
    }
}
