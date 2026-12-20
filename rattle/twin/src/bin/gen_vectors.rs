//! Writes `rattle/vectors/policy-v1.tsv`.
//!
//! Every expected response is written by hand here and asserted against the
//! in-process twin, the twin binary and the Rattle binary before a single row
//! is emitted — so the vectors cannot bake in a twin bug. Cases marked
//! `golden` carry the Python `lobby.py` expectations from
//! `golden/tasks_vectors.json`.

use lobby_policy_twin::respond_bytes;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Row {
    req: String,
    want: String,
}

fn rows() -> Vec<Row> {
    let mut r: Vec<Row> = Vec::new();
    let mut add = |req: &str, want: &str| {
        let req = if req.ends_with('\n') { req.to_string() } else { format!("{req}\n") };
        r.push(Row { req, want: want.to_string() })
    };

    // norm — golden/tasks_vectors.json norm_touch cases (Python expectations).
    for (inp, out) in [
        ("", "*"),
        (".", "*"),
        ("./", "*"),
        ("/", "*"),
        ("*", "*"),
        ("**", "**"),
        ("?", "?"),
        ("[a]", "[a]"),
        ("src/a.py", "src/a.py"),
        ("./src//a.py", "src/a.py"),
        ("src/./a.py", "src/a.py"),
        ("src/x/../a.py", "src/a.py"),
        ("../a.py", "../a.py"),
        ("/abs/path.py", "/abs/path.py"),
        ("//double/x", "//double/x"),
        ("///triple/x", "/triple/x"),
        ("src/", "src/"),
        ("src//", "src/"),
        ("src/a/", "src/a/"),
        ("src/*.py", "src/*.py"),
        ("src/**/*.rs", "src/**/*.rs"),
        ("a\\b\\c.py", "a/b/c.py"),
        ("a\\b\\*.py", "a/b/*.py"),
        (" src/a.py ", "src/a.py"),
        ("src/./", "src/"),
        ("src/../", ""),
        ("src/x/../../a", "a"),
        ("src/.../a", "src/.../a"),
        ("SRC/A.PY", "SRC/A.PY"),
        ("docs/my file.md", "docs/my file.md"),
        ("docs/a[0-9].txt", "docs/a[0-9].txt"),
        ("docs/a?b", "docs/a?b"),
        ("src/a*b/c.py", "src/a*b/c.py"),
        ("..", ".."),
        ("a/..", ""),
        ("x/y/z/../../w.py", "x/w.py"),
        ("C:/win/path.py", "C:/win/path.py"),
    ] {
        add(&format!("TOUCH1\tnorm\t{inp}"), &format!("{out}\n"));
    }

    // base — golden touch_base cases.
    for (inp, out) in [
        ("src/a.py", "src/a.py"),
        ("src/*.py", "src/"),
        ("a?b", "a"),
        ("a[b]", "a"),
        ("plain", "plain"),
        ("", ""),
        ("*.py", ""),
        ("a*b[c]", "a"),
    ] {
        add(&format!("TOUCH1\tbase\t{inp}"), &format!("{out}\n"));
    }

    // normpath — posix normpath corners.
    for (inp, out) in [
        ("", "."),
        ("/", "/"),
        ("//", "//"),
        ("///", "/"),
        ("a/b", "a/b"),
        ("a//b/./c", "a/b/c"),
        ("a/b/..", "a"),
        ("../a", "../a"),
        ("/../a", "/a"),
        ("a/../../b", "../b"),
        ("./.", "."),
        ("src/x/../../a", "a"),
    ] {
        add(&format!("TOUCH1\tnormpath\t{inp}"), &format!("{out}\n"));
    }

    // match — fnmatch glob.
    for (name, pat, out) in [
        ("src/a.py", "src/*.py", "1"),
        ("src/a.py", "src/*.rs", "0"),
        ("src/sub/a.py", "src/*.py", "1"),
        ("a1", "a[0-9]", "1"),
        ("ab", "a[!0-9]", "1"),
        ("a5", "a[!0-9]", "0"),
        ("a5", "a[0-9a-z]", "1"),
        ("a-", "a[0-9a-z]", "0"),
        ("abc", "a*", "1"),
        ("abc", "a*c", "1"),
        ("abc", "a?c", "1"),
        ("ac", "a?c", "0"),
        ("abc", "*", "1"),
        ("", "*", "1"),
        ("abc", "abc", "1"),
        ("a[b", "a[b", "1"),
        ("a[", "a[", "1"),
        ("a]", "a]", "1"),
        ("A.PY", "a.py", "0"),
        ("]", "[]a]", "1"),
        ("x", "[]a]", "0"),
        ("", "", "1"),
        ("src/a.py", "SRC/*.PY", "0"),
    ] {
        add(&format!("TOUCH1\tmatch\t{name}\t{pat}"), &format!("{out}\n"));
    }

    // overlap — golden touches_overlap plus wildcard/class/case corners.
    for (a, b, out) in [
        ("src/a.py", "src/a.py", "1"),
        ("src/a.py", "src/b.py", "0"),
        ("src/a.py", "src/*.py", "1"),
        ("src/a.py", "src/**", "1"),
        ("src/a.py", "src/", "1"),
        ("src/a.py", "docs/b.md", "0"),
        ("src/*.py", "docs/a.md", "0"),
        ("src/*.py", "src/sub/x.py", "1"),
        ("*", "docs/a.md", "1"),
        ("a/b", "a/b/c/d.py", "1"),
        ("a/b", "a/bc.py", "0"),
        ("../outside", "../outside/y", "0"),
        ("../outside", "../outside", "1"),
        ("/abs/x", "/abs/x", "1"),
        ("/abs/x", "/abs/y", "0"),
        ("SRC/A.PY", "src/a.py", "1"),
        ("src/../x", "x", "1"),
        ("src/a.py", "", "1"),
        ("docs/A.MD", "docs/*.md", "1"),
        ("src/a", "src/a/", "1"),
        ("a/*/c", "a/b/c", "1"),
        ("a?c", "abc", "1"),
        ("a[0-9].py", "a5.py", "1"),
    ] {
        add(&format!("TOUCH1\toverlap\t{a}\t{b}"), &format!("{out}\n"));
    }

    // junk — golden is_junk cases plus backslash and empty corners.
    for (inp, out) in [
        ("src/a.py", "0"),
        ("__pycache__/x.pyc", "1"),
        ("src/__pycache__/a.pyc", "1"),
        ("node_modules/x/y.js", "1"),
        (".git/config", "1"),
        ("src/.DS_Store", "1"),
        ("a/b/.ds_store", "1"),
        ("x.class", "1"),
        ("a.pyo", "1"),
        ("a.pyc", "1"),
        ("foo.egg-info/PKG-INFO", "1"),
        ("src/tests/test_a.py", "0"),
        (".pytest_cache/v/cache", "1"),
        ("src/.hidden/a.py", "0"),
        ("designer/x.py", "0"),
        ("a/.tox/y", "1"),
        (".eggs/z", "1"),
        ("sub/.ipynb_checkpoints/nb", "1"),
        ("build/x.o", "0"),
        ("docs/A.PYC", "1"),
        ("src/.ruff_cache/x", "1"),
        (".mypy_cache/m.json", "1"),
        ("src\\__pycache__\\a.pyc", "1"),
        ("", "0"),
        ("/.ds_store", "1"),
    ] {
        add(&format!("TOUCH1\tjunk\t{inp}"), &format!("{out}\n"));
    }

    // cover — golden touches_cover cases plus empty corners.
    for (touches, paths, out) in [
        ("src/*", "src/a.py,src/b/c.py,docs/readme.md,src/__pycache__/a.pyc", "docs/readme.md"),
        ("src/a.py", "src/a.py,src/b.py,src/a.py.bak", "src/b.py,src/a.py.bak"),
        ("docs/*.md,src/core/**", "docs/a.md,docs/b.txt,src/core/x.rs,src/core/sub/y.rs", ""),
        ("", "src/a.py,docs/x.md", ""),
        ("*", "a.py,b/c.md", ""),
        ("a/b", "a/b,a/b/c.py,a/bc.py,a/b.py", "a/bc.py,a/b.py"),
        ("src/", "src/x.py,other/x.py,src", "other/x.py"),
        ("../outside", "../outside/x.py,src/a.py", "../outside/x.py,src/a.py"),
        ("src/a.py,src/b.py", "src/a.py,src/b.py,src/c.py,node_modules/x.js", "src/c.py"),
        ("", "", ""),
        ("src/a.py", "", ""),
    ] {
        add(&format!("TOUCH1\tcover\t{touches}\t{paths}"), &format!("{out}\n"));
    }

    // conflict — golden task_conflicts cases plus empty corners.
    for (a, b, out) in [
        ("src/a.py", "src/a.py", "1"),
        ("src/a.py", "src/b.py", "0"),
        ("src/*.py", "docs/a.md", "0"),
        ("src/*.py", "src/sub/x.py", "1"),
        ("*", "docs/a.md", "1"),
        ("a/b", "a/b/c/d.py", "1"),
        ("docs/*.md,src/x.py", "docs/a.md", "1"),
        ("../outside", "../outside/y", "0"),
        ("x,y", "z", "0"),
        ("", "", "0"),
    ] {
        add(&format!("TOUCH1\tconflict\t{a}\t{b}"), &format!("{out}\n"));
    }

    // framing errors (exit 0, ERR line).
    add("TOUCH1\tnorm\tsrc/a.py\n\n", "ERR trailing_data\n");
    add("NOPE\tnorm\tsrc/a.py\n", "ERR bad_header\n");
    add("TOUCH1\n", "ERR bad_command\n");
    add("TOUCH1\tnorm\n", "ERR bad_arity\n");
    add("TOUCH1\tbase\n", "ERR bad_arity\n");
    add("TOUCH1\tnormpath\n", "ERR bad_arity\n");
    add("TOUCH1\tmatch\ta\n", "ERR bad_arity\n");
    add("TOUCH1\toverlap\ta\n", "ERR bad_arity\n");
    add("TOUCH1\tjunk\n", "ERR bad_arity\n");
    add("TOUCH1\tcover\ta\n", "ERR bad_arity\n");
    add("TOUCH1\tconflict\ta\n", "ERR bad_arity\n");
    add("TOUCH1\tnope\ta\n", "ERR bad_command\n");
    r.push(Row { req: "TOUCH1\tnorm\tsrc/a.py".to_string(), want: "ERR bad_line\n".to_string() });
    r
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out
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

fn main() {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let rattle = std::env::var("LOBBY_RATTLE_BIN")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| here.join("../build/lobby-policy-rattle").to_string_lossy().into_owned());
    let twin_bin = here.join("target/debug/lobby-policy-twin");
    let rows = rows();
    let mut tsv = String::from("# TOUCH1 wire vectors: request<TAB>exit<TAB>response, \\t \\n \\\\ escaped\n");
    for row in &rows {
        let req = row.req.clone();
        let want = row.want.as_str();
        let got = respond_bytes(req.as_bytes());
        assert_eq!(got, want, "in-process twin disagrees on {:?}", req);
        assert_eq!(run_bin(&twin_bin.to_string_lossy(), req.as_bytes()), want, "twin binary disagrees on {:?}", req);
        assert_eq!(run_bin(&rattle, req.as_bytes()), want, "rattle binary disagrees on {:?}", req);
        tsv.push_str(&format!("{}\t0\t{}\n", escape(&row.req), escape(want)));
    }
    let out = here.join("../vectors/policy-v1.tsv");
    std::fs::write(&out, tsv).expect("write vectors");
    eprintln!("wrote {} vectors to {}", rows.len(), out.display());
}
