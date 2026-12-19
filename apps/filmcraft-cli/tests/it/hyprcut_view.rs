//! A headless save of a `.tokigami` never loses its view: without the window's data folder the
//! view stays where the film had it; with `--data-dir` it goes to the side file there.

use std::path::Path;
use std::process::Output;

fn cli(xdg: &Path, args: &[&str]) -> Output {
    crate::filmcraft_command().env("XDG_DATA_HOME", xdg).env_remove("FILMCRAFT_DATA_DIR").env_remove("HYPRCUT_SKIN").args(args).output().expect("spawn the CLI")
}

fn ok(o: &Output) {
    assert!(o.status.success(), "failed: {}", String::from_utf8_lossy(&o.stderr));
}

fn view_inside(film: &Path) -> Option<serde_json::Value> {
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(film).unwrap()).unwrap();
    doc.get("view").filter(|v| !v.is_null()).cloned()
}

fn side_files(data: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(data.join("film-views")).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

#[test]
fn a_headless_save_keeps_a_tokigami_view_where_the_window_finds_it() {
    let dir = tempfile::tempdir().unwrap();
    let (xdg, window) = (dir.path().join("xdg"), dir.path().join("window-data"));
    std::fs::create_dir_all(&window).unwrap();
    let stock = dir.path().join("door.fcproj");
    ok(&cli(&xdg, &["--demo", "exec", "playhead.set", "seconds=3", "--save-as", stock.to_str().unwrap()]));
    // an old .tokigami: the same bytes, its view inside
    let film = dir.path().join("door.tokigami");
    std::fs::copy(&stock, &film).unwrap();
    let f = film.to_str().unwrap();
    assert!(view_inside(&film).is_some());

    // no --data-dir: the view stays in the film, no side file in the tool's own data folder
    ok(&cli(&xdg, &["--project", f, "--save", "exec", "playhead.set", "seconds=7"]));
    assert!(view_inside(&film).is_some(), "a headless save keeps the view inside");
    assert!(side_files(&xdg.join("tokigami")).is_empty(), "nothing in a folder the window never reads");

    // with the window's --data-dir: the view goes beside it, in that folder
    ok(&cli(&xdg, &["--data-dir", window.to_str().unwrap(), "--project", f, "--save", "exec", "playhead.set", "seconds=9"]));
    assert!(view_inside(&film).is_none(), "moved out");
    let side = side_files(&window);
    assert_eq!(side.len(), 1, "one side file in the window's folder");
    let kept = std::fs::read(&side[0]).unwrap();

    // a headless save now neither writes a default view inside nor touches the window's side file
    ok(&cli(&xdg, &["--project", f, "--save", "exec", "markers.add", "seconds=1", "name=x"]));
    assert!(view_inside(&film).is_none(), "no default view written over the kept one");
    assert_eq!(std::fs::read(&side[0]).unwrap(), kept, "the window's view is untouched");
    assert!(side_files(&xdg.join("tokigami")).is_empty());
}
