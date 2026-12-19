//! Hyprcut fork: every film file Tokigami has written still opens, a `.fcproj` plain save stays
//! stock, a `.tokigami` is written lean under our own header (AF-9), and Save a FilmCraft Copy
//! gives a film a FilmCraft build opens.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::Session;
use crate::hyprcut_view::set_test_dir;

/// The envelope keys a FilmCraft build knows.
const STOCK_KEYS: [&str; 5] = ["format", "schema_version", "generator", "project", "view"];

struct Dirs {
    root: PathBuf,
}

impl Dirs {
    /// A film folder and a data folder; side files are on for this thread until dropped.
    fn new(tag: &str) -> Dirs {
        let root = std::env::temp_dir().join(format!("hc-header-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("films")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        set_test_dir(Some(root.join("data")));
        Dirs { root }
    }
    fn film(&self, name: &str) -> String {
        self.root.join("films").join(name).to_string_lossy().into_owned()
    }
    fn put(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.film(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn opened(path: &str) -> Session {
    let mut s = Session::default();
    if let Err(e) = s.execute("file.open", json!({"path": path})) {
        panic!("{path} does not open: {e}");
    }
    s
}

/// The demo film with story notes and a cut: what his films hold.
fn edited_demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.execute("hyprcut.notes.set", json!({"text": "For: the door short\nOpen: the ending"})).unwrap();
    s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
    s
}

/// Stock's own film files from older schemas, each named for its version.
fn stock_fixtures() -> Vec<(String, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../format/tests/fixtures");
    let mut out: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "fcproj"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        .collect();
    out.sort();
    assert!(out.len() >= 5, "the older-schema fixtures are there: {}", out.len());
    out
}

/// What stock writes for the film open in `s` at `path`: the encoder's compact line, view inside.
fn stock_bytes(s: &Session, path: &str) -> Vec<u8> {
    let stored = crate::doc_path::project_for_document(&s.project, Some(path), |p| s.media.follow(p));
    filmcraft_format::encode_with_view(&stored, Some(&s.project_view()), false)
}

fn envelope_keys(bytes: &[u8]) -> Vec<String> {
    let v: Value = serde_json::from_slice(bytes).unwrap();
    v.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn every_film_file_tokigami_has_written_still_opens() {
    let d = Dirs::new("open");
    let mut s = edited_demo();
    let fcproj = d.film("door.fcproj");
    s.execute("file.saveCopy", json!({"path": fcproj})).unwrap();
    let stock = std::fs::read(&fcproj).unwrap();
    let today = d.film("today.tokigami");
    crate::hyprcut_format::set_test_lean(Some(true));
    s.execute("file.saveCopy", json!({"path": today})).unwrap();
    crate::hyprcut_format::set_test_lean(None);
    let want = opened(&fcproj);
    // each kind of file, as the build that wrote it left it
    let films = [
        ("a stock .fcproj, view inside", fcproj.clone()),
        ("a first .tokigami: the .fcproj bytes, compact, view inside", d.put("fmt1.tokigami", &stock)),
        ("a laid-out .tokigami with the view inside", d.put("af1.tokigami", &filmcraft_format::hyprcut_readable::layout(&stock))),
        ("today's .tokigami: lean, our header, view beside it, story notes", today),
    ];
    for (what, path) in &films {
        let bytes = std::fs::read(path).unwrap();
        let s = opened(path);
        assert_eq!(*s.project, *want.project, "{what}: the same film");
        assert_eq!(s.project_view(), want.project_view(), "{what}: opens where it was left");
        assert!(s.project.notes.contains("Open: the ending"), "{what}: keeps its story notes");
        assert!(filmcraft_format::decode(&bytes).is_ok(), "{what}: our reader reads it");
        let lean = filmcraft_format::hyprcut_lean::is_lean(&bytes);
        assert_eq!(filmcraft_format::hyprcut_lean::filmcraft_reads(&bytes), !lean, "{what}: a FilmCraft build reads every film but a lean one");
    }
    // stock's older schemas, under either name
    for (name, bytes) in stock_fixtures() {
        let a = opened(&d.put(&format!("{name}.fcproj"), &bytes));
        let b = opened(&d.put(&format!("{name}.tokigami"), &bytes));
        assert_eq!(*a.project, *b.project, "{name}: the same film under either name");
    }
}

#[test]
fn a_plain_save_of_any_fcproj_is_stock_a_tokigami_is_lean_and_its_filmcraft_copy_is_stock() {
    crate::hyprcut_format::set_test_lean(Some(true)); // HYPRCUT_LEAN_FILM=on
    let d = Dirs::new("save");
    let mut films = vec![("door".to_string(), {
        let p = d.film("door-src.fcproj");
        edited_demo().execute("file.saveCopy", json!({"path": p})).unwrap();
        std::fs::read(&p).unwrap()
    })];
    films.extend(stock_fixtures());
    for (name, bytes) in &films {
        // .fcproj: open, change one thing, plain save; the file is the stock encoder's line
        let path = d.put(&format!("{name}.fcproj"), bytes);
        let mut s = opened(&path);
        s.execute("hyprcut.notes.set", json!({"append": "resaved"})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), stock_bytes(&s, &path), "{name}.fcproj: a plain save is byte for byte stock");

        // .tokigami: lean under our own header; it reopens as saved
        let path = d.put(&format!("{name}.tokigami"), bytes);
        let mut s = opened(&path);
        s.execute("hyprcut.notes.set", json!({"append": "resaved"})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        let written = std::fs::read(&path).unwrap();
        let v: Value = serde_json::from_slice(&written).unwrap();
        assert_eq!(v["format"], filmcraft_format::hyprcut_lean::FORMAT, "{name}.tokigami: our own header");
        assert!(!filmcraft_format::hyprcut_lean::filmcraft_reads(&written), "{name}.tokigami: FilmCraft's reader refuses it");
        let read = filmcraft_format::decode(&written).unwrap_or_else(|e| panic!("{name}.tokigami: our reader reads it: {e}"));
        assert!(read.project.notes.ends_with("resaved"), "{name}.tokigami: with the edit");
        assert_eq!(*opened(&path).project, *s.project, "{name}.tokigami: reopens as saved");

        // Save a FilmCraft Copy: beside the film, byte for byte what stock writes for it there
        let r = s.execute(crate::hyprcut_filmcraft_copy::ID, json!({})).unwrap();
        let copy = crate::hyprcut_filmcraft_copy::default_path(&path);
        assert_eq!(r["path"], json!(copy));
        let copied = std::fs::read(&copy).unwrap();
        assert_eq!(copied, stock_bytes(&s, &copy), "{name}: the FilmCraft copy is byte for byte stock");
        let keys = envelope_keys(&copied);
        assert!(keys.iter().all(|k| STOCK_KEYS.contains(&k.as_str())), "{name}: only envelope keys FilmCraft knows: {keys:?}");
        assert!(filmcraft_format::hyprcut_lean::filmcraft_reads(&copied), "{name}: a FilmCraft build reads the copy");
        assert_eq!(s.path.as_deref(), Some(path.as_str()), "{name}: the film keeps its own file");
        assert_eq!(*opened(&copy).project, *s.project, "{name}: the copy is the same film");
        // a second call without a path keeps the first copy
        assert!(s.execute(crate::hyprcut_filmcraft_copy::ID, json!({})).is_err(), "{name}: an existing copy is kept");
        assert!(s.execute(crate::hyprcut_filmcraft_copy::ID, json!({"replace": true})).is_ok());
        assert!(s.execute(crate::hyprcut_filmcraft_copy::ID, json!({"path": d.film("x.tokigami")})).is_err(), "only a .fcproj");
    }
}

/// Lean by default (the ship after reader first, writer later). A plain save, a Save As, a
/// Save a Copy and the save worker all write a lean `.tokigami`. `HYPRCUT_LEAN_FILM=off` is the way
/// back to a film a build without the lean reader opens (one from before `95180952c`, which reads
/// FilmCraft's envelope and refuses our header): the same saves then write that envelope, which
/// stock's own decoder reads as the same film.
#[test]
fn by_default_every_tokigami_save_is_lean_and_off_writes_one_a_build_without_the_lean_reader_opens() {
    for lean in [true, false] {
        crate::hyprcut_format::set_test_lean(if lean { None } else { Some(false) });
        let d = Dirs::new(if lean { "default" } else { "off" });
        let mut s = edited_demo();
        let saved_as = d.film("as.tokigami");
        s.execute("file.saveAs", json!({"path": saved_as})).unwrap();
        s.execute("hyprcut.notes.set", json!({"append": "plain save"})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        let copy = d.film("copy.tokigami");
        s.execute("file.saveCopy", json!({"path": copy})).unwrap();
        // the window's save goes to the worker thread, with the switch as this thread has it
        s.execute("hyprcut.notes.set", json!({"append": "worker save"})).unwrap();
        crate::hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap();
        crate::hyprcut_save::wait(&mut s);
        for (what, path) in [("plain save and worker save", &saved_as), ("save a copy", &copy)] {
            let bytes = std::fs::read(path).unwrap();
            assert_eq!(filmcraft_format::hyprcut_lean::is_lean(&bytes), lean, "{what}: lean is {lean}");
            assert_eq!(filmcraft_format::hyprcut_lean::filmcraft_reads(&bytes), !lean, "{what}: a build without the lean reader opens it unless lean");
            assert_eq!(filmcraft_format::decode(&bytes).unwrap().project, *opened(path).project, "{what}: the same film there");
        }
        assert!(opened(&saved_as).project.notes.ends_with("worker save"), "the worker's save landed");
        crate::hyprcut_format::set_test_lean(None);
    }
}
