//! Hyprcut: the kit row in the media panel (Jesper Makes fork).
//!
//! One button per kit (a folder in the kits folder, see `filmcraft_engine::hyprcut_bins`): a click
//! puts the kit in the film, in a bin of its name. A kit that is in the film already shows a tick.
//! At the right end, Sort files the loose media into bins and `+ From the drives` opens quick
//! import, which puts what he picks in the bin shown. The kits folder is read by a worker
//! thread, so a slow drive never holds up the window; the engine commands do the work, so the
//! control door and the agent can do what the buttons do.
//!
//! One hook: `panels/project.rs` calls [`row`] above the list.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Rect, pos2, vec2};
use filmcraft_engine::hyprcut_bins::{self, Kit};
use serde_json::{Value, json};

use crate::FilmcraftApp;

const ROW_H: f32 = 24.0;
/// Between two rows of kits.
const ROW_GAP: f32 = 4.0;

/// Where each kit button goes: (row, x from the row's start). The first row has `first_room` (the
/// two buttons at its right end take the rest), the others all of `room`. A kit wider than a row
/// gets a row of its own. Pure. The project panel's kind tabs wrap with it too.
pub(crate) fn pack(widths: &[f32], first_room: f32, room: f32, gap: f32) -> Vec<(usize, f32)> {
    let mut out = Vec::with_capacity(widths.len());
    let (mut row, mut x) = (0, 0.0);
    for &w in widths {
        let fits = if row == 0 { first_room } else { room };
        let full = if x > 0.0 { x + w > fits } else { row == 0 && w > first_room };
        if full {
            row += 1;
            x = 0.0;
        }
        out.push((row, x));
        x += w + gap;
    }
    out
}
/// The kits folder is read again this long after the last time, while the panel shows.
const AGAIN: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Found {
    home: PathBuf,
    kits: Vec<Kit>,
    /// False until the first read came back.
    read: bool,
}

#[derive(Default)]
struct State {
    found: Arc<Mutex<Found>>,
    reading: Arc<AtomicBool>,
    asked: Option<Instant>,
    /// The film's media paths, kept until the film changes (the address of the project).
    film: (usize, HashSet<String>),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn read_kits(st: &mut State, data_dir: Option<PathBuf>) {
    if st.reading.swap(true, Ordering::Relaxed) {
        return;
    }
    st.asked = Some(Instant::now());
    let (found, reading) = (st.found.clone(), st.reading.clone());
    let done = reading.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-kits".into()).spawn(move || {
        let home = hyprcut_bins::home(data_dir.as_deref());
        let kits = hyprcut_bins::scan(&home);
        if let Ok(mut f) = found.lock() {
            *f = Found { home, kits, read: true };
        }
        reading.store(false, Ordering::Relaxed);
    });
    if spawned.is_err() {
        done.store(false, Ordering::Relaxed);
    }
}

/// What a kit's button says and whether the whole kit is in the film.
pub fn label(kit: &Kit, film: &HashSet<String>) -> (String, bool) {
    let inside = kit.files.iter().filter(|f| film.contains(*f)).count();
    if inside == kit.files.len() { (format!("\u{2713} {}", kit.name), true) } else { (format!("+ {}", kit.name), false) }
}

fn said(result: Result<Value, String>, kit: &str) -> String {
    match result {
        Err(e) => e,
        Ok(v) => {
            let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
            let errors: Vec<&str> = v.get("errors").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            let (added, already) = (n("added"), n("already"));
            if !errors.is_empty() {
                tlf!("{kit}: {added} files added, {failed} could not be read: {first}", kit, added, failed = errors.len(), first = errors[0])
            } else if added == 0 {
                tlf!("{kit} is in the film already", kit)
            } else if already > 0 {
                tlf!("{kit}: {added} new files added, {already} were there", kit, added, already)
            } else {
                tlf!("{kit}: {added} files added", kit, added)
            }
        }
    }
}

fn sorted(result: Result<Value, String>) -> String {
    match result {
        Err(e) => e,
        Ok(v) => {
            let bins: Vec<String> = v.get("bins").and_then(Value::as_object).map(|m| m.iter().map(|(k, n)| format!("{k} {n}")).collect()).unwrap_or_default();
            if bins.is_empty() {
                tl!("Nothing loose to sort: every file is in a bin").to_string()
            } else {
                tlf!("Sorted into bins: {bins}", bins = bins.join(", "))
            }
        }
    }
}

/// Draw the kit row at `y` in the media panel's `rect`; gives back where the list may start.
pub fn row(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, y: f32, pre: &str) -> f32 {
    if !crate::hyprcut::enabled() {
        return y;
    }
    let Ok(mut slot) = STATE.lock() else { return y };
    let st = slot.get_or_insert_with(State::default);
    if st.asked.is_none_or(|t| t.elapsed() > AGAIN) {
        read_kits(st, app.session.persistence.as_ref().map(|p| p.data_dir.clone()));
    }
    let project = Arc::as_ptr(&app.session.project) as usize;
    if st.film.0 != project {
        st.film = (project, hyprcut_bins::film_paths(&app.session.project));
    }
    let (home, kits, read) = match st.found.lock() {
        Ok(f) => (f.home.clone(), f.kits.clone(), f.read),
        Err(_) => return y,
    };
    let t = crate::hyprcut::tokens();
    let first = Rect::from_min_size(pos2(rect.min.x + 8.0, y), vec2(rect.width() - 16.0, ROW_H));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(first).id_salt((pre, "kits")).layout(egui::Layout::right_to_left(egui::Align::Center)));
    child.set_clip_rect(first.intersect(ui.clip_rect()));
    let mut add: Option<Kit> = None;
    // Sort and From the drives at the right end of the first row; the kits fill from the left and
    // wrap to more rows, so none is drawn under those two (it was at a narrow panel).
    let r = child
        .add(egui::Button::new(tl!("Sort")).small())
        .on_hover_text(tl!("File the loose media into bins: footage, voice-over, music, sound effects, graphics"));
    app.auto.add(&format!("{pre}.sortBins"), r.rect, "Sort");
    let sort = r.clicked();
    let r =
        child.add(egui::Button::new(tl!("+ From the drives")).small()).on_hover_text(tl!("Find more files on the drives and bring them into the bin shown"));
    app.auto.add(&format!("{pre}.fromDrives"), r.rect, "+ From the drives");
    let more = r.clicked();
    let gap = ui.spacing().item_spacing.x;
    let first_room = (r.rect.min.x - gap - first.min.x).max(0.0);
    let left = Rect::from_min_max(first.min, pos2(first.min.x + first_room, first.max.y));
    let hint = if !read {
        Some(tl!("reading kits").to_string())
    } else if kits.is_empty() {
        Some(tlf!("no kits yet: put a folder of files in {home}", home = home.display()))
    } else {
        None
    };
    if let Some(hint) = hint {
        // one line, cut short of the buttons
        ui.put(left, egui::Label::new(egui::RichText::new(hint).small().color(t.text_faint)).truncate());
    }
    let texts: Vec<(String, bool)> = kits.iter().map(|kit| label(kit, &st.film.1)).collect();
    let pad = ui.spacing().button_padding.x * 2.0;
    // a small button draws its words in the Body style (egui `Button::small`)
    let font = egui::TextStyle::Body.resolve(ui.style());
    let widths: Vec<f32> = texts.iter().map(|(text, _)| ui.painter().layout_no_wrap(text.clone(), font.clone(), t.text_faint).size().x + pad).collect();
    let places = pack(&widths, first_room, first.width(), gap);
    let rows = places.iter().map(|(row, _)| row + 1).max().unwrap_or(1);
    for ((kit, (text, inside)), ((row, x), w)) in kits.iter().zip(&texts).zip(places.iter().zip(&widths)) {
        let tip = if *inside {
            tlf!("All {n} files are in the film", n = kit.files.len())
        } else {
            tlf!("Add the {n} files of {folder} to the film", n = kit.files.len(), folder = kit.folder)
        };
        let at = Rect::from_min_size(pos2(first.min.x + x, y + *row as f32 * (ROW_H + ROW_GAP)), vec2(w.min(first.width()), ROW_H));
        let r = ui.put(at, egui::Button::new(text.as_str()).small().truncate()).on_hover_text(tip);
        app.auto.add(&format!("{pre}.kit.{}", kit.name), r.rect, text);
        if r.clicked() {
            add = Some(kit.clone());
        }
    }
    let area = Rect::from_min_size(first.min, vec2(first.width(), rows as f32 * ROW_H + (rows - 1) as f32 * ROW_GAP));
    drop(slot);
    if let Some(kit) = add {
        let params = json!({"name": kit.name, "folder": kit.folder, "paths": kit.files});
        // the drive is asked on a worker first (hyprcut_import_ahead)
        crate::hyprcut_import_ahead::execute(app, "hyprcut.kit.add", params, move |app, r| app.ui.status = said(r, &kit.name));
    }
    if sort {
        let r = app.session.execute("hyprcut.bins.sort", json!({}));
        app.ui.status = sorted(r.map_err(|e| e.to_string()));
    }
    if more && let Err(e) = crate::menus::invoke(app, ui.ctx(), "file.import", json!({})) {
        app.ui.status = e;
    }
    area.max.y + 4.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No kit button reaches into the room of Sort and From the drives: the kits wrap instead.
    #[test]
    fn hyprcut_kits_wrap_before_the_buttons_at_the_right_end() {
        let widths = [90.0, 120.0, 80.0, 140.0, 60.0];
        for (first_room, room) in [(250.0, 450.0), (60.0, 260.0), (1000.0, 1200.0)] {
            let places = pack(&widths, first_room, room, 6.0);
            assert_eq!(places.len(), widths.len());
            for ((row, x), w) in places.iter().zip(widths) {
                let fits = if *row == 0 { first_room } else { room };
                assert!(x + w <= fits || *x == 0.0 && *row > 0, "kit at row {row}, x {x}, {w} wide runs past {fits}");
            }
            assert!(places.windows(2).all(|p| p[0].0 <= p[1].0), "kits keep their order");
        }
        assert!(pack(&widths, 1000.0, 1200.0, 6.0).iter().all(|(row, _)| *row == 0), "all on one row when there is room");
    }

    #[test]
    fn a_kit_shows_a_tick_only_when_all_of_it_is_in_the_film() {
        let kit = Kit {
            name: "Sound effects".into(),
            folder: "/k/Sound effects".into(),
            files: vec!["/k/Sound effects/a.wav".into(), "/k/Sound effects/b.wav".into()],
        };
        let mut film: HashSet<String> = ["/k/Sound effects/a.wav".to_string()].into();
        assert!(!label(&kit, &film).1, "half a kit is still to add");
        film.insert("/k/Sound effects/b.wav".into());
        assert!(label(&kit, &film).1);
    }

    #[test]
    fn the_status_line_says_what_did_not_come_in() {
        let line = said(Ok(json!({"added": 2, "already": 0, "errors": ["/k/x.wav: not a sound file"]})), "Sound effects");
        assert!(line.contains("x.wav") && line.contains('2'), "{line}");
    }
}
