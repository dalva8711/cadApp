use kernel_bench_common::{
    box_mesh, case_base, check_mesh, read_jsonl, run_case, time_median, write_jsonl, Mesh, Row,
    Status,
};

fn k_box() -> Mesh {
    box_mesh([0.0; 3], [40.0, 30.0, 20.0])
}

#[test]
fn from_mesh_pass_and_fail() {
    // A plain box against K11b's 36000 → fail on volume; against an id with
    // no target → pass on watertight + positive volume.
    let c = check_mesh(&k_box());
    let r = Row::from_mesh("t", "K11b", &c);
    assert_eq!(r.status, Status::Fail);
    assert!(r.reason.as_deref().unwrap().contains("rel_err"));
    let r = Row::from_mesh("t", "custom", &c);
    assert_eq!(r.status, Status::Pass, "{:?}", r.reason);
    assert_eq!(r.watertight, Some(true));
    assert_eq!(r.triangles, Some(12));

    let mut holed = k_box();
    holed.indices.pop();
    let r = Row::from_mesh("t", "custom", &check_mesh(&holed));
    assert_eq!(r.status, Status::Fail);
    assert_eq!(r.watertight, Some(false));
}

#[test]
fn from_mesh_passes_within_volume_tolerance() {
    // Scale z so the box volume is 36000·(1 + 5e-4): inside 1e-3.
    let m = box_mesh([0.0; 3], [60.0, 30.0, 20.0 * (1.0 + 5e-4)]);
    let r = Row::from_mesh("t", "K11b", &check_mesh(&m));
    assert_eq!(r.status, Status::Pass, "{:?}", r.reason);
    assert!(r.rel_err.unwrap() < 1e-3);
    let m = box_mesh([0.0; 3], [60.0, 30.0, 20.0 * (1.0 + 2e-3)]);
    assert_eq!(
        Row::from_mesh("t", "K11b", &check_mesh(&m)).status,
        Status::Fail
    );
}

#[test]
fn json_shape_is_stable() {
    let mut r = Row::none("truck", "K10:K3", "fillet returned None");
    r.note("seam split");
    let line = r.to_json_line();
    let v: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["status"], "none");
    assert_eq!(v["case"], "K10:K3");
    assert_eq!(v["expected_faces"], 8);
    for key in [
        "kernel",
        "case",
        "status",
        "reason",
        "volume",
        "brep_volume",
        "expected_volume",
        "rel_err",
        "watertight",
        "watertight_report",
        "faces",
        "expected_faces",
        "edges",
        "op_ms_median",
        "tess_ms",
        "triangles",
        "bbox",
        "notes",
    ] {
        assert!(v.get(key).is_some(), "missing {key}");
    }
    for s in [
        Status::Pass,
        Status::Fail,
        Status::None,
        Status::Error,
        Status::Panic,
    ] {
        let txt = serde_json::to_string(&s).unwrap();
        assert_eq!(txt, txt.to_lowercase());
    }
}

#[test]
fn jsonl_roundtrip() {
    let dir = std::env::temp_dir().join(format!("kbench-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("x.jsonl");
    let rows = vec![
        Row::from_mesh("x", "K11c", &check_mesh(&k_box())),
        Row::error("x", "K11a", "radius too large"),
    ];
    write_jsonl(&path, &rows).unwrap();
    assert_eq!(read_jsonl(&path).unwrap(), rows);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn run_case_catches_panics() {
    let r = run_case("k", "K11a", || panic!("boom {}", 42));
    assert_eq!(r.status, Status::Panic);
    assert_eq!(r.reason.as_deref(), Some("panic: boom 42"));
    let r = run_case("k", "K11a", || panic!("static"));
    assert_eq!(r.reason.as_deref(), Some("panic: static"));
    let r = run_case("k", "K2", || Row::error("k", "K2", "nope"));
    assert_eq!(r.status, Status::Error);
}

#[test]
fn fail_keeps_non_pass_status() {
    let mut r = Row::error("k", "K1", "e");
    r.fail("x");
    assert_eq!(r.status, Status::Error);
    assert_eq!(r.reason.as_deref(), Some("e; x"));
}

#[test]
fn time_median_runs_n_times() {
    let mut calls = 0;
    let (ms, last) = time_median(5, || {
        calls += 1;
        calls
    });
    assert_eq!(calls, 5);
    assert_eq!(last, 5);
    assert!(ms >= 0.0 && ms.is_finite());
    let (_, last) = time_median(0, || 7); // n = 0 still runs once
    assert_eq!(last, 7);
}

#[test]
fn case_ids() {
    assert_eq!(case_base("K10:K3"), "K3");
    assert_eq!(case_base("K1"), "K1");
}
