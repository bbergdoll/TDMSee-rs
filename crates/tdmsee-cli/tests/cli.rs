use std::path::PathBuf;

use assert_cmd::Command;

fn coverage() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/TDMSee Test Coverage.tdms")
}

fn tdmsee(args: &[&str]) -> (bool, String, String) {
    let out = Command::cargo_bin("tdmsee")
        .unwrap()
        .arg(args[0])
        .arg(coverage())
        .args(&args[1..])
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn info_summarises_file() {
    let (ok, out, _) = tdmsee(&["info"]);
    assert!(ok);
    assert!(out.starts_with("TDMSee Test Coverage.tdms\n2.3 MB • 11 groups • 43 channels\n"));
    assert!(out.contains("datetime          2026-09-22 14:30:00.000"));
}

#[test]
fn info_json() {
    let (ok, out, _) = tdmsee(&["info", "--json"]);
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["groups"].as_array().unwrap().len(), 11);
    assert_eq!(v["fully_indexed"], true);
    assert_eq!(v["groups"][1]["channels"][0]["sample_rate"], 100000.0);
}

#[test]
fn channels_filter_with_wildcards() {
    let (ok, out, _) = tdmsee(&["channels", "-f", "Length ?"]);
    assert!(ok);
    assert!(out.contains("Length 7"));
    assert!(!out.contains("Length 1000"));
    assert!(out.ends_with("4 of 43 channels match \"Length ?\"\n"));
}

#[test]
fn read_window_prints_absolute_index() {
    let (ok, out, _) = tdmsee(&["read", "DUT A/VBatt", "Labels", "-s", "2", "-p", "2"]);
    assert!(ok);
    assert_eq!(
        out,
        "Index\tVBatt [V]\tLabels\n2\t12.002000\t\n3\t12.003000\théllo wörld\n"
    );
}

#[test]
fn stats_over_window() {
    let (ok, out, _) = tdmsee(&["stats", "--json", "Interleaved/Z", "--all"]);
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v[0]["statistics"]["samples"], 2000);
    assert_eq!(v[0]["statistics"]["min"], 0.0);
    assert_eq!(v[0]["statistics"]["max"], 0.9995);
}

#[test]
fn export_csv_matches_app_format() {
    let (ok, out, _) = tdmsee(&[
        "export",
        "-o",
        "-",
        "Waveforms/Square 5 Hz",
        "Labels",
        "-s",
        "5",
        "-p",
        "3",
    ]);
    assert!(ok);
    assert_eq!(
        out,
        "Index,Square 5 Hz [A],Labels\n0,1.0,\"quote \"\" and apostrophe '\"\n1,1.0,\"comma, semicolon; tab\there\"\n2,1.0,\"line\nbreak\"\n"
    );
}

#[test]
fn ambiguous_channel_names_are_reported() {
    let (ok, _, err) = tdmsee(&["read", "VBatt"]);
    assert!(!ok);
    assert!(err.contains("DUT A/VBatt, DUT B/VBatt"));
}

#[test]
fn invalid_file_reports_recovery_suggestion() {
    let out = Command::cargo_bin("tdmsee")
        .unwrap()
        .args(["info", concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("Invalid TDMS file format."));
    assert!(err.contains("Make sure the selected file has a .tdms extension"));
}

#[test]
fn local_time_uses_the_system_zone() {
    let run = |args: &[&str]| {
        let out = Command::cargo_bin("tdmsee")
            .unwrap()
            .env("TZ", "America/New_York")
            .args(args)
            .arg(coverage())
            .args(["Event Time", "-p", "1"])
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(
        run(&["read"]),
        "Index\tEvent Time\n0\t2026-09-22 14:30:00.000\n"
    );
    assert_eq!(
        run(&["read", "--local-time"]),
        "Index\tEvent Time\n0\t2026-09-22 10:30:00.000-04:00\n"
    );
    assert_eq!(
        run(&["--local-time", "export", "-o", "-"]),
        "Index,Event Time\n0,2026-09-22 10:30:00.000-04:00\n"
    );
}
