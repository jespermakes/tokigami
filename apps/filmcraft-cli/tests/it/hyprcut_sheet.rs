//! `sheet` end to end: an unchanged sheet writes nothing, an edited one is saved into the film.

use std::process::Output;

use serde_json::Value;

fn cli(args: &[&str]) -> Output {
    crate::filmcraft_command().args(args).output().expect("spawn the CLI")
}

fn ok(o: &Output) -> String {
    assert!(o.status.success(), "failed: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn an_unchanged_sheet_writes_nothing_and_an_edited_one_saves() {
    let dir = tempfile::tempdir().unwrap();
    let film = dir.path().join("door.fcproj");
    let film = film.to_str().unwrap();
    ok(&cli(&["--demo", "exec", "markers.add", "seconds=1", "name=start", "--save-as", film]));
    let sheet = ok(&cli(&["sheet", film]));
    assert!(sheet.lines().any(|l| l.starts_with('c')), "{sheet}");
    let unchanged = dir.path().join("unchanged.txt");
    std::fs::write(&unchanged, &sheet).unwrap();
    let bytes = std::fs::read(film).unwrap();
    let r: Value = serde_json::from_str(&ok(&cli(&["sheet", film, "--apply", unchanged.to_str().unwrap()]))).unwrap();
    assert_eq!(r["applied"], 0);
    assert_eq!(std::fs::read(film).unwrap(), bytes, "an unchanged sheet does not write the film");

    let edited = sheet.replacen("\"start\"", "\"door opens\"", 1);
    assert_ne!(edited, sheet);
    let path = dir.path().join("edited.txt");
    std::fs::write(&path, &edited).unwrap();
    let dry: Value = serde_json::from_str(&ok(&cli(&["sheet", film, "--apply", path.to_str().unwrap(), "--dry-run"]))).unwrap();
    assert_eq!(dry["applied"], 1);
    assert_eq!(std::fs::read(film).unwrap(), bytes, "a dry run does not write the film");
    ok(&cli(&["sheet", film, "--apply", path.to_str().unwrap()]));
    assert!(ok(&cli(&["sheet", film])).contains("\"door opens\""), "the edit was saved into the film");
}

#[test]
fn a_sheet_with_lines_missing_saves_nothing_and_a_marked_line_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let film = dir.path().join("door.fcproj");
    let film = film.to_str().unwrap();
    ok(&cli(&["--demo", "exec", "markers.add", "seconds=1", "name=start", "--save-as", film]));
    let sheet = ok(&cli(&["sheet", film]));
    let bytes = std::fs::read(film).unwrap();
    // half the clip lines gone (a cut-off paste): refused, the file untouched
    let clip_lines: Vec<&str> = sheet.lines().filter(|l| l.starts_with('c')).collect();
    let cut: String = sheet.lines().filter(|l| !clip_lines[clip_lines.len() / 2..].contains(l)).map(|l| format!("{l}\n")).collect();
    let path = dir.path().join("cut.txt");
    std::fs::write(&path, &cut).unwrap();
    let o = cli(&["sheet", film, "--apply", path.to_str().unwrap()]);
    assert!(!o.status.success(), "a sheet with missing lines is refused");
    assert!(String::from_utf8_lossy(&o.stderr).contains("leaves out"), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read(film).unwrap(), bytes, "nothing was saved");
    // the marker's line marked with - is the one way to delete it
    let marked = sheet.lines().map(|l| if l.starts_with('m') && l.contains("\"start\"") { format!("-{l}\n") } else { format!("{l}\n") }).collect::<String>();
    std::fs::write(&path, &marked).unwrap();
    ok(&cli(&["sheet", film, "--apply", path.to_str().unwrap()]));
    assert!(!ok(&cli(&["sheet", film])).contains("\"start\""), "the marked marker is gone");
}

/// Every clip line's anchor (`c12#7f3a`) by its id part (`c12`).
fn anchors(sheet: &str) -> std::collections::BTreeMap<String, String> {
    sheet
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|w| w.starts_with('c') && w.contains('#'))
        .map(|w| (w.split('#').next().unwrap_or_default().to_string(), w.to_string()))
        .collect()
}

#[test]
fn anchors_survive_save_and_reopen_and_a_stale_one_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let film = dir.path().join("door.fcproj");
    let film = film.to_str().unwrap();
    ok(&cli(&["--demo", "exec", "markers.add", "seconds=1", "name=start", "--save-as", film]));
    let before = anchors(&ok(&cli(&["sheet", film])));
    // every run of the CLI opens the film from disk again
    assert_eq!(before, anchors(&ok(&cli(&["sheet", film]))), "a reopen gives the same anchors");
    let (id, old) = before.iter().next_back().map(|(k, v)| (k.clone(), v.clone())).unwrap();
    let r: Value = serde_json::from_str(&ok(&cli(&["sheet-edit", film, &format!("{old} label \"by anchor\"")]))).unwrap();
    assert_eq!(r["applied"], 1, "{r}");
    let after = anchors(&ok(&cli(&["sheet", film])));
    assert_ne!(after[&id], old, "the edited clip's tag changed and was saved");
    for (k, v) in &before {
        if *k != id {
            assert_eq!(&after[k], v, "{k} kept its tag across the save");
        }
    }
    // the old anchor is refused, the film stays byte-equal, and the refusal carries the line now
    let bytes = std::fs::read(film).unwrap();
    let o = cli(&["sheet-edit", film, &format!("{old} start +1")]);
    assert!(!o.status.success(), "a stale anchor is refused");
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains(&after[&id]) && e.contains("by anchor"), "{e}");
    assert_eq!(std::fs::read(film).unwrap(), bytes, "nothing was saved");
}
