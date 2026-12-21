//! Hyprcut fork, improvement spec RE-01 (our design notes on lost work, 18 Dec 2026): with the skin on,
//! an import waits for a worker to read the drive. A drop on the timeline still lands where it was
//! dropped once the files are in, and an import asked in one film never lands in another.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::support::{Drive, Launch, builder, demo_session, egui_rect};

crate::support::driver!(Driver);

impl Driver {
    fn skinned() -> Self {
        filmcraft_ui_egui::hyprcut::enable();
        let mut s = demo_session();
        s.execute("file.newSequence", json!({"name":"Drop test","width":1280,"height":720,"fps":24})).unwrap();
        Self::open(s, builder())
    }

    /// A point 60 px into the clip area of V1, below the ruler.
    fn point_on_v1(&mut self) -> egui::Pos2 {
        let row = egui_rect(self.expect_rect("timeline.track.V1.target"));
        let panel = egui_rect(self.expect_rect("panel.Timeline"));
        let top = self.element_rect("timeline.ruler").map_or(row.min.y, |r| row.min.y.max((r[1] + r[3]) as f32));
        egui::pos2(panel.min.x + self.app().ui.timeline.header_w + 60.0, (top + row.max.y) / 2.0)
    }

    /// Drops `paths` with the pointer at `at`, as the OS does, and returns once the import waits
    /// for its worker (before the worker's answer is taken in).
    fn drop_now(&mut self, at: egui::Pos2, paths: &[PathBuf]) {
        self.harness.input_mut().events.push(egui::Event::PointerMoved(at));
        self.frames(1);
        for path in paths {
            self.harness.input_mut().dropped_files.push(std::sync::Arc::new(OsFile(path.clone())));
        }
        self.frames(1);
        self.harness.input_mut().dropped_files.clear();
        for _ in 0..5 {
            if filmcraft_ui_egui::hyprcut_import_ahead::waiting_count() > 0 {
                return;
            }
            self.frames(1);
        }
        panic!("the drop's import did not wait for the drive (status: {})", self.app().ui.status);
    }

    /// Frames until no import waits for its worker (at most 10 s).
    fn until_imported(&mut self) {
        let start = std::time::Instant::now();
        while filmcraft_ui_egui::hyprcut_import_ahead::waiting_count() > 0 && start.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            self.frames(1);
        }
        self.frames(1);
    }

    fn v1_spans(&mut self) -> Vec<(i64, i64)> {
        let q = self.app().session.active_sequence().unwrap();
        let mut v: Vec<_> = q.video_tracks.iter().flat_map(|t| t.items.iter()).map(|i| (i.start.0, i.end().0)).collect();
        v.sort();
        v
    }
}

#[derive(Debug)]
struct OsFile(PathBuf);

impl egui::DroppedFile for OsFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn still(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/ui-egui");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    image::RgbaImage::from_pixel(64, 36, image::Rgba([40, 140, 220, 255])).save(&p).unwrap();
    p
}

/// Files dropped on V1 are placed there after the deferred import, end to end from the drop,
/// even when the playhead moved while the drive was read.
#[test]
fn a_drop_whose_import_waits_lands_where_it_was_dropped() {
    let mut d = Driver::skinned();
    let at = d.point_on_v1();
    let files: Vec<PathBuf> = ["re01_drop_a.png", "re01_drop_b.png"].into_iter().map(still).collect();
    d.drop_now(at, &files);
    d.exec("playhead.set", json!({"seconds": 30.0}));
    d.until_imported();
    let status = d.app().ui.status.clone();
    let spans = d.v1_spans();
    assert_eq!(spans.len(), 2, "both files are placed, not only imported (status: {status})");
    assert!(spans.windows(2).all(|w| w[0].1 == w[1].0), "end to end: {spans:?}");
    let playhead = d.app().session.playhead().0;
    assert!(spans[0].0 < playhead, "placed at the drop, not at the playhead it moved to: {spans:?} vs {playhead}");
}

/// A drop whose film is replaced before the drive answered imports nothing into the new film.
#[test]
fn a_drop_into_a_film_that_was_closed_imports_nothing() {
    let mut d = Driver::skinned();
    let at = d.point_on_v1();
    d.drop_now(at, &[still("re01_gone.png")]);
    d.exec("file.newProject", json!({"force": true}));
    let items = d.app().session.project.items.len();
    d.until_imported();
    assert_eq!(d.app().session.project.items.len(), items, "nothing lands in the film opened since");
    let status = d.app().ui.status.clone();
    assert!(status.contains("not imported"), "the status line says so: {status}");
}
