//! Golden vectors for the Rattle task-rule core (`rattle/core/src/main.rt`):
//! every row of `rattle/vectors/policy-v1.tsv` must be answered identically by
//! the in-process Rust twin, the twin binary and the Rattle binary.

use lobby_core::policy::{respond_bytes, MAX_INPUT};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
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
fn golden_vectors_match_twin_and_rattle() {
    let required = std::env::var("LOBBY_REQUIRE_RATTLE").is_ok();
    let rattle = rattle_bin();
    if required {
        assert!(rattle.is_some(), "LOBBY_REQUIRE_RATTLE set but no Rattle binary found");
    }
    let twin_bin = std::env::var("LOBBY_TWIN_BIN").ok().filter(|p| !p.is_empty());
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rattle/vectors");
    let mut n = 0usize;
    for name in ["policy-v1.tsv", "git-v1.tsv"] {
        let text = std::fs::read_to_string(dir.join(name)).expect("read vectors");
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 3, "vector row needs 3 columns: {line}");
            let req = unescape(cols[0]);
            let exit: i32 = cols[1].parse().expect("exit code");
            let want = unescape(cols[2]);
            assert_eq!(exit, 0);
            let got = respond_bytes(req.as_bytes());
            assert_eq!(got, want, "twin mismatch on {req:?}");
            if let Some(p) = &rattle {
                let r = run_bin(p, req.as_bytes());
                assert_eq!(r, want, "rattle mismatch on {req:?}");
            }
            if let Some(p) = &twin_bin {
                let t = run_bin(p, req.as_bytes());
                assert_eq!(t, want, "twin binary mismatch on {req:?}");
            }
            n += 1;
        }
    }
    assert!(n >= 160, "only {n} vectors read");
    eprintln!("golden vectors: {n} rows; twin_bin={} rattle={}", twin_bin.is_some(), rattle.is_some());
}

#[test]
fn oversize_and_non_ascii_are_rejected() {
    let big = vec![b'a'; MAX_INPUT + 1];
    assert_eq!(respond_bytes(&big), "ERR too_large\n");
    if let Some(p) = rattle_bin() {
        assert_eq!(run_bin(&p, &big), "ERR too_large\n");
    }
    let non_ascii = b"TOUCH1\tnorm\tsrc/\xc3\xa9.py\n";
    assert_eq!(respond_bytes(non_ascii), "ERR non_ascii\n");
    if let Some(p) = rattle_bin() {
        assert_eq!(run_bin(&p, non_ascii), "ERR non_ascii\n");
    }
}
