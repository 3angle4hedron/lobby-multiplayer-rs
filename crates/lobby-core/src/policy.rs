//! `TOUCH1` wire for the Rattle task-rule core (`rattle/core/src/main.rt`).
//!
//! The pure-Rust twin (`rattle/twin`) and the Rattle binary both speak this
//! wire: one tab-separated request line on stdin, one response line on stdout,
//! exit 0 (errors are `ERR <kind>` lines). Fields are ASCII-only. Lists are
//! comma-separated and must not contain commas themselves.
//!
//! The decisions themselves are the functions in [`crate::tasks`]; this module
//! only frames them, so the Rust twin and the rest of the repo share one
//! implementation.

use crate::tasks;

/// Input ceiling shared with the Rattle core (`MAX_INPUT`).
pub const MAX_INPUT: usize = 1 << 20;

fn split_tabs(s: &str) -> Vec<&str> {
    s.split('\t').collect()
}

fn parse_list(s: &str) -> Vec<String> {
    if s.is_empty() {
        Vec::new()
    } else {
        s.split(',').map(str::to_string).collect()
    }
}

fn flag(b: bool) -> &'static str {
    if b {
        "1"
    } else {
        "0"
    }
}

fn handle(line: &str) -> String {
    let fields = split_tabs(line);
    if fields.first().copied() != Some("TOUCH1") {
        return "ERR bad_header\n".to_string();
    }
    let Some(cmd) = fields.get(1).copied() else {
        return "ERR bad_command\n".to_string();
    };
    match cmd {
        "norm" => {
            if fields.len() != 3 {
                return "ERR bad_arity\n".to_string();
            }
            format!("{}\n", tasks::norm_touch(fields[2]))
        }
        "base" => {
            if fields.len() != 3 {
                return "ERR bad_arity\n".to_string();
            }
            format!("{}\n", tasks::touch_base(fields[2]))
        }
        "normpath" => {
            if fields.len() != 3 {
                return "ERR bad_arity\n".to_string();
            }
            format!("{}\n", tasks::posix_normpath(fields[2]))
        }
        "match" => {
            if fields.len() != 4 {
                return "ERR bad_arity\n".to_string();
            }
            format!("{}\n", flag(tasks::fnmatch(fields[2], fields[3])))
        }
        "overlap" => {
            if fields.len() != 4 {
                return "ERR bad_arity\n".to_string();
            }
            format!("{}\n", flag(tasks::touches_overlap(fields[2], fields[3])))
        }
        "junk" => {
            if fields.len() != 3 {
                return "ERR bad_arity\n".to_string();
            }
            format!("{}\n", flag(tasks::is_junk(fields[2])))
        }
        "cover" => {
            if fields.len() != 4 {
                return "ERR bad_arity\n".to_string();
            }
            let ts = parse_list(fields[2]);
            let ps = parse_list(fields[3]);
            format!("{}\n", tasks::touches_cover(&ts, &ps).join(","))
        }
        "conflict" => {
            if fields.len() != 4 {
                return "ERR bad_arity\n".to_string();
            }
            let a = parse_list(fields[2]);
            let b = parse_list(fields[3]);
            format!("{}\n", flag(tasks::task_conflicts(&a, &b)))
        }
        _ => "ERR bad_command\n".to_string(),
    }
}

/// Answer a whole stdin buffer as the Rattle core does, including framing errors.
pub fn respond_bytes(buf: &[u8]) -> String {
    if buf.len() > MAX_INPUT {
        return "ERR too_large\n".to_string();
    }
    if buf.iter().any(|b| *b >= 128) {
        return "ERR non_ascii\n".to_string();
    }
    let s: String = buf.iter().map(|b| *b as char).collect();
    let Some(body) = s.strip_suffix('\n') else {
        return "ERR bad_line\n".to_string();
    };
    if body.bytes().any(|c| c == 10) {
        return "ERR trailing_data\n".to_string();
    }
    handle(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_errors() {
        assert_eq!(respond_bytes(b"TOUCH1\tnorm\tsrc/a.py"), "ERR bad_line\n");
        assert_eq!(respond_bytes(b"NOPE\tnorm\tsrc/a.py\n"), "ERR bad_header\n");
        assert_eq!(respond_bytes(b"TOUCH1\n"), "ERR bad_command\n");
        assert_eq!(respond_bytes(b"TOUCH1\tnorm\n"), "ERR bad_arity\n");
        assert_eq!(respond_bytes(b"TOUCH1\tnorm\tsrc/a.py\n\n"), "ERR trailing_data\n");
        assert_eq!(respond_bytes(b"TOUCH1\tnorm\tsrc/a\xc3\xa9.py\n"), "ERR non_ascii\n");
        assert_eq!(respond_bytes(&vec![b'a'; MAX_INPUT + 1]), "ERR too_large\n");
    }

    #[test]
    fn wire_answers_match_tasks() {
        assert_eq!(respond_bytes(b"TOUCH1\tnorm\t./src//a.py\n"), "src/a.py\n");
        assert_eq!(respond_bytes(b"TOUCH1\toverlap\tsrc/*.py\tsrc/a.py\n"), "1\n");
        assert_eq!(respond_bytes(b"TOUCH1\toverlap\tsrc/a.py\tdocs/b.md\n"), "0\n");
        assert_eq!(respond_bytes(b"TOUCH1\tjunk\tsrc/__pycache__/a.pyc\n"), "1\n");
        assert_eq!(respond_bytes(b"TOUCH1\tcover\tsrc/a.py\tREADME.md,src/a.py,src/b.py\n"), "README.md,src/b.py\n");
        assert_eq!(respond_bytes(b"TOUCH1\tcover\t\tsrc/a.py\n"), "\n");
        assert_eq!(respond_bytes(b"TOUCH1\tconflict\ta/*,x\tb/c,src/a.py\n"), "0\n");
    }
}
