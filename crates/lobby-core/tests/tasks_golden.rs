//! Golden parity against the Python `lobby.py` task rules.
//! Vectors: golden/tasks_vectors.json, captured by golden/gen_tasks_vectors.py.

use lobby_core::tasks::*;
use std::path::PathBuf;

fn vectors() -> serde_json::Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../golden/tasks_vectors.json");
    serde_json::from_str(&std::fs::read_to_string(&p).expect("golden/tasks_vectors.json")).unwrap()
}

fn s(v: &serde_json::Value) -> String {
    v.as_str().unwrap().to_string()
}

#[test]
fn norm_touch_matches_python() {
    let v = vectors();
    let cases = v["norm_touch"].as_array().unwrap();
    assert!(cases.len() >= 30);
    for c in cases {
        let got = norm_touch(&s(&c["in"]));
        assert_eq!(got, s(&c["out"]), "norm_touch({:?})", s(&c["in"]));
    }
}

#[test]
fn touch_base_matches_python() {
    let v = vectors();
    for c in v["touch_base"].as_array().unwrap() {
        assert_eq!(
            touch_base(&s(&c["in"])),
            s(&c["out"]),
            "touch_base({:?})",
            s(&c["in"])
        );
    }
}

#[test]
fn touches_overlap_matches_python() {
    let v = vectors();
    let cases = v["touches_overlap"].as_array().unwrap();
    assert!(cases.len() >= 800);
    let mut trues = 0;
    for c in cases {
        let got = touches_overlap(&s(&c["a"]), &s(&c["b"]));
        if got {
            trues += 1;
        }
        assert_eq!(
            got,
            c["out"].as_bool().unwrap(),
            "touches_overlap({:?}, {:?})",
            s(&c["a"]),
            s(&c["b"])
        );
    }
    assert!(trues > 100 && trues < cases.len());
}

#[test]
fn is_junk_matches_python() {
    let v = vectors();
    for c in v["is_junk"].as_array().unwrap() {
        assert_eq!(
            is_junk(&s(&c["in"])),
            c["out"].as_bool().unwrap(),
            "is_junk({:?})",
            s(&c["in"])
        );
    }
}

#[test]
fn touches_cover_matches_python() {
    let v = vectors();
    for c in v["touches_cover"].as_array().unwrap() {
        let touches: Vec<String> = c["touches"].as_array().unwrap().iter().map(s).collect();
        let paths: Vec<String> = c["paths"].as_array().unwrap().iter().map(s).collect();
        let got = touches_cover(&touches, &paths);
        let want: Vec<String> = c["out"].as_array().unwrap().iter().map(s).collect();
        assert_eq!(got, want, "touches_cover({:?}, {:?})", touches, paths);
    }
}

#[test]
fn task_conflicts_matches_python() {
    let v = vectors();
    for c in v["task_conflicts"].as_array().unwrap() {
        let a: Vec<String> = c["a"].as_array().unwrap().iter().map(s).collect();
        let b: Vec<String> = c["b"].as_array().unwrap().iter().map(s).collect();
        assert_eq!(
            task_conflicts(&a, &b),
            c["out"].as_bool().unwrap(),
            "task_conflicts({:?}, {:?})",
            a,
            b
        );
    }
}
