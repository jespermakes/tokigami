// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork: `validate` and `schema` from the outside. `hc file` reads the exit status:
//! 0 opens, 1 does not, 2 this build has no `validate` (stock).

use serde_json::Value;

fn cli(args: &[&str], skin: &str) -> std::process::Output {
    crate::filmcraft_command().env("HYPRCUT_SKIN", skin).args(args).output().expect("spawn filmcraft-cli")
}

#[test]
fn validate_answers_by_exit_status_and_names_the_place() {
    let dir = tempfile::tempdir().unwrap();
    let film = dir.path().join("demo.tokigami");
    let film = film.to_str().unwrap();
    let saved = cli(&["--demo", "exec", "file.saveCopy", &format!("path={film}")], "on");
    assert!(saved.status.success(), "{}", String::from_utf8_lossy(&saved.stderr));
    assert_eq!(cli(&["validate", film], "on").status.code(), Some(0));

    let mut doc: Value = serde_json::from_slice(&std::fs::read(film).unwrap()).unwrap();
    doc["project"]["name"] = Value::from(5);
    std::fs::write(film, serde_json::to_vec(&doc).unwrap()).unwrap();
    let out = cli(&["validate", film, "--json"], "on");
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["errors"][0]["path"], "/project/name");

    assert_eq!(cli(&["validate", film], "off").status.code(), Some(2), "stock has no validate");
}

#[test]
fn schema_describes_the_film_envelope() {
    let out = cli(&["schema"], "on");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let schema: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(schema["properties"]["project"]["$ref"].is_string());
    assert!(schema["$defs"].as_object().is_some_and(|d| d.len() > 50));
}
