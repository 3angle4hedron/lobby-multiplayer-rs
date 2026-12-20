//! Deterministic differential sweep: a pseudo-random stream of `TOUCH1`
//! requests (ASCII only) answered by the in-process Rust twin, the twin binary
//! and the Rattle binary; every answer must be byte-identical.

use lobby_core::policy::respond_bytes;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const PIECES: &[&str] = &[
    "src",
    "docs",
    "a",
    "b",
    "c",
    "x.py",
    "A.PY",
    "a.py",
    "b.md",
    "d.rs",
    "sub",
    "deep",
    "__pycache__",
    "node_modules",
    ".git",
    ".DS_Store",
    ".pyc",
    ".pyo",
    ".class",
    ".egg-info",
    "foo.egg-info",
    ".tox",
    "test_a.py",
    "..",
    ".",
    "*",
    "**",
    "?",
    "[",
    "]",
    "[a-z]",
    "[!0-9]",
    "[0-9]",
    "-",
    " ",
    "\\",
    "C:",
    ".",
];

const COMMANDS: &[&str] = &["norm", "base", "normpath", "match", "overlap", "junk", "cover", "conflict"];

/// Push failure messages the `GIT1 pushkind` sweep feeds through the classifier.
const PUSH_MSGS: &[&str] = &[
    "",
    "ok",
    "! [rejected] main -> main (non-fast-forward)",
    "! [rejected] main -> main (fetch first)",
    "updates were rejected because the remote contains work that you do",
    "tip of your current branch is behind",
    "cannot lock ref 'refs/heads/main'",
    "remote: error: pre-receive hook declined",
    "protected branch update failed",
    "gh006",
    "remote rejected",
    "fatal: authentication failed for 'https://x'",
    "permission denied (publickey)",
    "fatal: could not read username",
    "fatal: could not read from remote repository",
    "terminal prompts disabled",
    "the requested url returned error: 403",
    "fatal: something else entirely",
];

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }

    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

/// A random touch-like path: 1..4 pieces joined by `/`, with the odd
/// leading `/`, `./`, `../` or trailing `/`.
fn path(rng: &mut Lcg) -> String {
    let mut s = String::new();
    match rng.below(12) {
        0 => s.push('/'),
        1 => s.push_str("./"),
        2 => s.push_str("../"),
        3 => s.push_str("//"),
        _ => {}
    }
    let n = 1 + rng.below(4);
    let mut i = 0;
    while i < n {
        if i > 0 {
            s.push('/');
            if rng.below(8) == 0 {
                s.push('/');
            }
        }
        s.push_str(rng.pick(PIECES));
        i += 1;
    }
    if rng.below(6) == 0 {
        s.push('/');
    }
    s
}

fn list(rng: &mut Lcg) -> String {
    let n = rng.below(4);
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < n {
        parts.push(path(rng));
        i += 1;
    }
    parts.join(",")
}

fn gen(rng: &mut Lcg, i: usize) -> String {
    // Fixed templates every 8th case guarantee every command and outcome.
    let template = if i.is_multiple_of(8) {
        match (i / 8) % 10 {
            0 => format!("TOUCH1\tnorm\t{}", path(rng)),
            1 => format!("TOUCH1\tbase\t{}", path(rng)),
            2 => format!("TOUCH1\tnormpath\t{}", path(rng)),
            3 => format!("TOUCH1\tmatch\t{}\t{}", path(rng), path(rng)),
            4 => format!("TOUCH1\toverlap\t{}\t{}", path(rng), path(rng)),
            5 => format!("TOUCH1\tjunk\t{}", path(rng)),
            6 => format!("TOUCH1\tcover\t{}\t{}", list(rng), list(rng)),
            7 => format!("TOUCH1\tconflict\t{}\t{}", list(rng), list(rng)),
            8 => format!("GIT1\tsyncplan\t{}\t{}", list(rng), list(rng)),
            _ => format!(
                "GIT1\tpushkind\t{}\t{}",
                if rng.below(3) == 0 { "0" } else { "1" },
                PUSH_MSGS[rng.below(PUSH_MSGS.len())]
            ),
        }
    } else if rng.below(4) == 0 {
        if rng.below(2) == 0 {
            format!("GIT1\tsyncplan\t{}\t{}", list(rng), list(rng))
        } else {
            format!(
                "GIT1\tpushkind\t{}\t{}",
                if rng.below(3) == 0 { "0" } else { "1" },
                PUSH_MSGS[rng.below(PUSH_MSGS.len())]
            )
        }
    } else {
        let cmd = COMMANDS[rng.below(COMMANDS.len())];
        match cmd {
            "norm" | "base" | "normpath" | "junk" => format!("TOUCH1\t{cmd}\t{}", path(rng)),
            "match" | "overlap" => format!("TOUCH1\t{cmd}\t{}\t{}", path(rng), path(rng)),
            _ => format!("TOUCH1\t{cmd}\t{}\t{}", list(rng), list(rng)),
        }
    };
    format!("{template}\n")
}

fn rattle_bin() -> Option<String> {
    if let Ok(p) = std::env::var("LOBBY_RATTLE_BIN") {
        if !p.is_empty() {
            return Some(p);
        }
    }
    let default = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../rattle/build/lobby-policy-rattle");
    if default.exists() {
        Some(default.to_string_lossy().into_owned())
    } else {
        None
    }
}

fn run_bin(path: &str, input: &[u8]) -> String {
    let mut child = Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {path}: {e}"));
    child.stdin.as_mut().expect("stdin").write_all(input).expect("write stdin");
    let out = child.wait_with_output().expect("wait");
    assert_eq!(out.status.code(), Some(0), "{path} exit status");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn randomized_sweep_agrees() {
    let required = std::env::var("LOBBY_REQUIRE_RATTLE").is_ok();
    let rattle = rattle_bin();
    if required {
        assert!(rattle.is_some(), "LOBBY_REQUIRE_RATTLE set but no Rattle binary found");
    }
    let twin_bin = std::env::var("LOBBY_TWIN_BIN").ok().filter(|p| !p.is_empty());
    if rattle.is_none() {
        eprintln!("differential sweep: no Rattle binary; twin in-process only");
    }
    let mut rng = Lcg(0x9e3779b97f4a7c15);
    let cases = 1200usize;
    for i in 0..cases {
        let req = gen(&mut rng, i);
        assert!(req.is_ascii(), "generator emits ASCII only");
        let twin = respond_bytes(req.as_bytes());
        if let Some(p) = &rattle {
            let r = run_bin(p, req.as_bytes());
            assert_eq!(r, twin, "rattle mismatch on {req:?}");
        }
        if let Some(p) = &twin_bin {
            let t = run_bin(p, req.as_bytes());
            assert_eq!(t, twin, "twin binary mismatch on {req:?}");
        }
    }
    eprintln!("differential sweep: {cases} cases; rattle={} twin_bin={}", rattle.is_some(), twin_bin.is_some());
}
