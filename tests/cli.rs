//! Runs the command in this process, and once as the built `legibility` program.
//!
//! Coverage of a spawned program is not collected on every platform, so the
//! cases call `run_cli` directly and one test checks the program itself.

use std::path::{Path, PathBuf};
use std::process::Command;
use visual_legibility_report::cli::run_cli;
use visual_legibility_report::png::encode;

const LIMITS: &str = r#"{"min_unit_background_contrast":3.0,"min_text_contrast":4.5,"min_silhouette_difference":0.15,"silhouette_size":16,"unit_floor_distance":0.05,"index":{"formula":"weighted_sum","weights":{"contrast":0.4,"silhouette":0.3,"path":0.3},"contrast_full":10.0,"silhouette_full":1.0}}"#;
const ZONES: &str = r#"{"regions":[{"kind":"background","name":"sky","rect":[0,0,32,8]},{"kind":"unit","name":"a","rect":[0,8,8,8]},{"kind":"unit","name":"b","rect":[16,8,8,8]},{"kind":"path","name":"road","rect":[0,16,32,16]}]}"#;

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("vlr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn legibility(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_cli(&args, 1_700_000_000, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn program(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_legibility"))
        .args(args)
        .output()
        .unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn report_command_end_to_end() {
    let d = fresh("e2e");
    let caps = d.join("caps");
    std::fs::create_dir_all(&caps).unwrap();
    let mut px = Vec::new();
    for y in 0..32usize {
        for x in 0..32usize {
            let on = (8..16).contains(&y) && (x < 8 || (16..24).contains(&x));
            px.extend(if on { [250u8, 250, 250] } else { [30, 30, 30] });
        }
    }
    std::fs::write(caps.join("shot.png"), encode(32, 32, 3, &px).unwrap()).unwrap();
    let zones = d.join("zones.json");
    let limits = d.join("limits.json");
    std::fs::write(&zones, ZONES).unwrap();
    std::fs::write(&limits, LIMITS).unwrap();
    let out = d.join("out");
    let args = [
        "report",
        s(&caps),
        "--regions",
        s(&zones),
        "--limits",
        s(&limits),
        "--out",
        s(&out),
    ];
    let (code, stdout, _) = legibility(&args);
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.contains("advisory") && stdout.contains("weights"));
    assert!(!stdout.contains(s(&d)));
    for f in [
        "report.json",
        "legibility.json",
        "shot/greyscale.png",
        "shot/confusing_zones.png",
    ] {
        assert!(out.join(f).exists(), "{f}");
    }
    let report = std::fs::read_to_string(out.join("report.json")).unwrap();
    assert!(report.contains("\"verdict\":\"advisory\"") && !report.contains(s(&d)));
    let (code, _, err) = legibility(&args);
    assert_eq!(code, 2);
    assert!(err.contains("output-exists"));
    let mut again = args.to_vec();
    again.push("--apply");
    assert_eq!(legibility(&again).0, 0);
    let empty = d.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let out2 = d.join("out2");
    let none = [
        "report",
        s(&empty),
        "--regions",
        s(&zones),
        "--limits",
        s(&limits),
        "--out",
        s(&out2),
    ];
    assert_eq!(legibility(&none).0, 3);
    let (code, stdout, _) = program(&again);
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.contains("advisory"));
    assert_eq!(program(&args).0, 2);
    std::fs::remove_dir_all(&out2).unwrap();
    assert_eq!(program(&none).0, 3);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn usage_errors_exit_two() {
    assert_eq!(legibility(&[]).0, 2);
    assert_eq!(legibility(&["report"]).0, 2);
    assert_eq!(legibility(&["report", "x", "--bogus"]).0, 2);
    assert_eq!(
        legibility(&["report", "x", "y", "--regions", "z", "--out", "o"]).0,
        2
    );
    let (code, _, err) = legibility(&[
        "report",
        "/nonexistent-dir",
        "--regions",
        "z.json",
        "--out",
        "o",
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("usage:"));
}

#[test]
fn an_option_is_never_taken_as_the_value_of_another() {
    let (code, _, err) = legibility(&[
        "report",
        "captures",
        "--regions",
        "z.json",
        "--out",
        "o",
        "--limits",
        "--apply",
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("--limits needs a value"), "{err}");
    let (code, _, err) = legibility(&["report", "captures", "--out"]);
    assert_eq!(code, 2);
    assert!(err.contains("--out needs a value"), "{err}");
}
