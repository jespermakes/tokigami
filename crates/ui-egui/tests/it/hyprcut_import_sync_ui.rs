//! Tokigami (our design notes on the import window, 19 Dec 2026): a folder sync asked over the control
//! channel answers at once with a job, and its result comes from `hyprcut.job.result`. A sync of
//! a big film folder walks thousands of files: the call used to wait for all of it and ran out
//! of the control channel's 60 s.

use std::path::PathBuf;

use serde_json::json;

use crate::support::{Drive, Launch, builder, demo_session};

crate::support::driver!(Driver);

/// A folder with a sub-folder, a still in each.
fn folder() -> PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/ui-egui/sync-job");
    let sub = dir.join("stills");
    std::fs::create_dir_all(&sub).unwrap();
    for p in [dir.join("a.png"), sub.join("b.png")] {
        image::RgbaImage::from_pixel(64, 36, image::Rgba([200, 120, 40, 255])).save(&p).unwrap();
    }
    dir
}

#[test]
fn a_sync_over_the_control_channel_answers_with_a_job_and_the_job_holds_its_result() {
    filmcraft_ui_egui::hyprcut::enable();
    let mut d = Driver::open(demo_session(), builder());
    let dir = folder();
    let first = d.exec(filmcraft_engine::hyprcut_import_window::SYNC, json!({"path": dir.to_string_lossy()}));
    assert_eq!(first["running"], json!(true), "the call answers before the walk is done: {first}");
    let job = first["job"].as_u64().expect("a job to ask");
    let start = std::time::Instant::now();
    let done = loop {
        let r = d.exec(filmcraft_engine::hyprcut_bg_job::RESULT, json!({"job": job}));
        if r["done"] == json!(true) || start.elapsed().as_secs() > 20 {
            break r;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        d.frames(1);
    };
    assert_eq!(done["done"], json!(true), "the job ends: {done}");
    assert!(done["result"]["items"].as_array().map_or(0, Vec::len) >= 2, "the job holds the sync's own answer: {done}");
    let bins = &d.app().session.project.root;
    assert!(
        bins.children.iter().any(|e| matches!(e, filmcraft_project::BinEntry::Bin(b) if b.name == "sync-job")),
        "the folder came in as a bin: {done} {:?}",
        bins.children
            .iter()
            .map(|e| match e {
                filmcraft_project::BinEntry::Bin(b) => b.name.clone(),
                _ => "item".into(),
            })
            .collect::<Vec<_>>()
    );
}
