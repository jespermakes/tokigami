//! Hyprcut: File > Import from Another Editor… and File > Export for Another Editor… (Jesper Makes
//! fork).
//!
//! Import picks a file and the reader follows from the file. Every format (a Premiere project,
//! FCPXML from Final Cut Pro or DaVinci Resolve, Premiere XML, OpenTimelineIO, Kdenlive, EDL, AAF,
//! OMF) is read on the Premiere import's worker (`hyprcut_premiere`, the card says how far), from
//! a menu and from the control channel alike (SP-06). Export asks which editor the film is for,
//! then where to save it, and writes it on a worker of its own: the window never waits on the
//! drive. After either, a card lists what did not come across, and for an export how to open
//! the file in that editor (AGENTS.md rule 15). A control call answers `deferred` at once; the
//! card and the status line say how it went.
//!
//! Hooks: `menus::route_command` asks [`route`] first, `menu_model::rows` calls [`place`],
//! `app/frame.rs` calls [`show`], `hyprcut_premiere` calls [`on_worker`], [`edl_rate`] and
//! [`imported`].

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};

use craft::host::PickRequest;
use craft::menu::Row;
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamResult};
use filmcraft_engine::hyprcut_interchange::table::{self as ix, Editor};
use filmcraft_engine::hyprcut_interchange::{EXPORT, IMPORT};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::panels::command_forms::{self, Accepted, FormOwner};

/// The card after an import or export.
#[derive(Clone, Default)]
struct Card {
    title: String,
    how: String,
    lines: Vec<String>,
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);

/// The export on its worker: the editor's name and where the answer comes.
struct Exporting {
    editor: String,
    /// The job a caller reads the answer from (`hyprcut.job.result`).
    job: u64,
    rx: Receiver<Result<Value, String>>,
}

static EXPORTING: Mutex<Option<Exporting>> = Mutex::new(None);

/// The frame rate a control call asked an EDL to be read at, by path, until the worker takes it.
static RATES: Mutex<Option<HashMap<String, f64>>> = Mutex::new(None);

/// A control call's import on the Premiere worker: its job and the path, until [`imported`] or the
/// worker's end without an answer (a failure: the status line says why).
static IMPORTING: Mutex<Option<(u64, String)>> = Mutex::new(None);

fn set_card(card: Option<Card>) {
    *CARD.lock().unwrap_or_else(PoisonError::into_inner) = card;
}

/// Whether `path` is read on the Premiere import's worker (by its name: no drive call).
pub fn on_worker(path: &str) -> bool {
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "prproj" | "fcpxml" | "fcpxmld" | "xml" | "otio" | "kdenlive" | "edl" | "aaf" | "omf")
}

/// The rate the worker reads an EDL at (it names none): the one a control call asked for, else
/// the open sequence's, as the command in place reads it. `hyprcut_premiere`'s spawn asks.
pub fn edl_rate(app: &FilmcraftApp, path: &str) -> Option<filmcraft_time::FrameRate> {
    let asked = RATES.lock().unwrap_or_else(PoisonError::into_inner).as_mut().and_then(|m| m.remove(path));
    asked
        .filter(|r| r.is_finite() && *r > 0.0)
        .map(filmcraft_time::FrameRate::from_f64)
        .or_else(|| app.session.active_sequence().map(|q| q.settings.frame_rate))
}

/// `menu_model::rows` hook: Import from Another Editor… right after Import…, Export for Another
/// Editor… right after the Export submenu.
pub fn place(rows: &mut Vec<Row>) {
    let take = |rows: &mut Vec<Row>, id: &str| rows.iter().position(|r| r.command.id == id).map(|i| rows.remove(i));
    if let Some(row) = take(rows, IMPORT) {
        let at = rows.iter().position(|r| r.command.id == "file.import").map_or(rows.len(), |i| i + 1);
        rows.insert(at, row);
    }
    if let Some(row) = take(rows, EXPORT) {
        // the menu tree puts a submenu where its first row stands: right after that row is right after the submenu
        let at = rows.iter().position(|r| r.path.len() > 1 && r.path[0] == "File" && r.path[1] == "Export").map_or(rows.len(), |i| i + 1);
        rows.insert(at, row);
    }
}

/// `menus::route_command` hook: from a menu, the commands without a path ask for it.
pub fn route(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value, menu: bool) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    if let Some(r) = crate::hyprcut_online::route(app, ctx, id, params) {
        return Some(r); // SP-06: Bring Online, from a menu or a call
    }
    if !menu {
        // SP-06: a control call reads and writes on the workers too; it answers `deferred` at once
        return match id {
            IMPORT if params.get("path").and_then(Value::as_str).is_some_and(on_worker) => {
                if let (Some(path), Some(fps)) = (params.get("path").and_then(Value::as_str), params.get("fps").and_then(Value::as_f64)) {
                    RATES.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(HashMap::new).insert(path.to_string(), fps);
                }
                let path = params.get("path").and_then(Value::as_str).unwrap_or_default().to_string();
                let mut r = crate::hyprcut_premiere::defer(app, ctx, IMPORT, params, true)?;
                if let Ok(v) = &mut r {
                    let job = filmcraft_engine::hyprcut_bg_job::start(IMPORT);
                    v["job"] = json!(job);
                    *IMPORTING.lock().unwrap_or_else(PoisonError::into_inner) = Some((job, path));
                }
                Some(r)
            }
            EXPORT => Some(export_on_worker(app, ctx, params)),
            _ => None,
        };
    }
    match id {
        IMPORT if params.get("path").is_none() => Some(pick_import(app, ctx, params.get("bin").and_then(Value::as_u64))),
        EXPORT if params.get("path").is_none() || params.get("editor").is_none() => {
            if let Err(e) = filmcraft_engine::find_command(id).map_or(Ok(()), |c| (c.enabled)(&app.session)) {
                return Some(Err(e));
            }
            Some(open_export(app, ctx, params.get("editor").and_then(Value::as_str).and_then(Editor::from_id)))
        }
        // An import from the menu with a path that is not read on the worker: run it, then show the card.
        IMPORT => {
            if params.get("path").and_then(Value::as_str).is_some_and(on_worker) {
                return None; // `hyprcut_premiere::defer` takes it
            }
            let r = app.session.execute(IMPORT, params.clone()).map_err(|e| e.to_string());
            if let Ok(v) = &r {
                imported(v);
            }
            Some(r)
        }
        EXPORT => Some(export_on_worker(app, ctx, params)),
        _ => None,
    }
}

/// `hyprcut.interchange.export` with its path and editor, written on a worker (SP-06). The card
/// comes when it is done.
fn export_on_worker(app: &mut FilmcraftApp, ctx: &egui::Context, params: &Value) -> Result<Value, String> {
    filmcraft_engine::find_command(EXPORT).map_or(Ok(()), |c| (c.enabled)(&app.session))?;
    let mut slot = EXPORTING.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.is_some() {
        return Err("An export for another editor is still being written".into());
    }
    let editor = params.get("editor").and_then(Value::as_str).and_then(Editor::from_id).map_or_else(|| "another editor".to_string(), |e| e.name().to_string());
    let job = filmcraft_engine::hyprcut_interchange::export_worker(&app.session, params);
    let (tx, rx) = std::sync::mpsc::channel();
    let wake = ctx.clone();
    std::thread::Builder::new()
        .name("hyprcut-export-for-editor".into())
        .spawn(move || {
            let _ = tx.send(job().map_err(|e| e.to_string()));
            wake.request_repaint();
        })
        .map_err(|e| format!("The export could not start: {e}"))?;
    app.ui.status = format!("Exporting for {editor}…");
    let job = filmcraft_engine::hyprcut_bg_job::start(EXPORT);
    *slot = Some(Exporting { editor, job, rx });
    Ok(json!({"deferred": true, "job": job, "path": params.get("path")}))
}

/// A control call's import whose worker ended without [`imported`]: it failed, and the status
/// line holds why (`hyprcut_premiere::tick` puts it there).
fn import_ended(app: &FilmcraftApp) {
    let mut slot = IMPORTING.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.is_some()
        && !crate::hyprcut_premiere::panel_state()["busy"].as_bool().unwrap_or(false)
        && let Some((job, path)) = slot.take()
    {
        filmcraft_engine::hyprcut_bg_job::finish(job, Err(format!("{path}: {}", app.ui.status)));
    }
}

/// The export's answer, once its worker is done (from [`show`], each frame).
fn take_export(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let mut slot = EXPORTING.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(job) = slot.as_ref() else { return };
    let answer = match job.rx.try_recv() {
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        Ok(r) => r,
        Err(TryRecvError::Disconnected) => Err("the export stopped without an answer".into()),
    };
    let (editor, id) = (job.editor.clone(), job.job);
    *slot = None;
    drop(slot);
    filmcraft_engine::hyprcut_bg_job::finish(id, answer.clone());
    match answer {
        Ok(v) => exported(app, &v),
        Err(e) => app.ui.status = format!("Export for {editor} failed, nothing was written: {e}"),
    }
}

fn pick_import(app: &mut FilmcraftApp, ctx: &egui::Context, bin: Option<u64>) -> Result<Value, String> {
    let request = PickRequest::open("import").filter("Films from other editors", &ix::EXTENSIONS);
    let ctx = ctx.clone();
    app.pick_ui(request, move |app, picked| {
        let Some(path) = picked.first_path() else { return };
        let params = json!({"path": path.to_string_lossy(), "bin": bin});
        if let Err(e) = crate::menus::invoke_command(app, &ctx, IMPORT, params) {
            app.ui.status = e;
        }
    });
    Ok(json!({"dialog": "pick"}))
}

/// After an import from another editor (the worker's or in place): the card, when something
/// did not come across.
pub fn imported(v: &Value) {
    if let Some((job, _)) = IMPORTING.lock().unwrap_or_else(PoisonError::into_inner).take() {
        filmcraft_engine::hyprcut_bg_job::finish(job, Ok(v.clone()));
    }
    let lines = lines(v);
    if lines.is_empty() {
        set_card(None);
        return;
    }
    let what = v["format"].as_str().unwrap_or("the file");
    set_card(Some(Card { title: tlf!("Imported from {what}", what = what), how: String::new(), lines }));
}

fn exported(app: &mut FilmcraftApp, v: &Value) {
    let editor = v["editor"].as_str().unwrap_or_default();
    app.ui.status = format!("Exported for {editor}: {}", v["path"].as_str().unwrap_or_default());
    set_card(Some(Card { title: format!("Exported for {editor}"), how: v["howToOpen"].as_str().unwrap_or_default().to_string(), lines: lines(v) }));
}

fn lines(v: &Value) -> Vec<String> {
    v["notCarried"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
}

// ------------------------------------------------------------------ the export dialog

fn open_export(app: &mut FilmcraftApp, ctx: &egui::Context, editor: Option<Editor>) -> Result<Value, String> {
    let sequence = app.session.state.active_sequence.map(|s| s.0);
    let title = app.session.state.active_sequence.and_then(|s| app.session.project.item(s)).map(|i| i.name.clone()).unwrap_or_default();
    let first = editor.unwrap_or(Editor::PremierePro).id().to_string();
    let form = HostedParamDialog::new(ctx, "hyprcutExportForEditor", DialogFields::new(), move |fields| {
        let editors: Vec<(String, String)> = Editor::ALL.iter().map(|e| (e.id().to_string(), format!("{}  (.{})", e.name(), e.extension()))).collect();
        let mut rows =
            vec![Param::new("editor", "The film is for:", ParamKind::radio(editors.into_iter().map(|(k, v)| (k, v.into())).collect(), Some(first.clone())))];
        if fields.text("editor") == Some(Editor::FinalCutPro.id()) {
            rows.push(Param::new("bundle", "Write a Final Cut bundle (.fcpxmld)", ParamKind::bool(false)).check_caption(""));
        }
        ParamDialog::new("hyprcutExportForEditor", "Export for Another Editor", rows).accent_ok(true)
    });
    command_forms::open(app, ctx, form, Box::new(ExportOwner { title, sequence }))
}

struct ExportOwner {
    title: String,
    sequence: Option<u64>,
}

impl FormOwner for ExportOwner {
    fn accept(&mut self, app: &mut FilmcraftApp, ctx: &egui::Context, result: &ParamResult) -> Accepted {
        let Some(editor) = result.fields.text("editor").and_then(Editor::from_id) else {
            return Accepted::Refused("Pick an editor.".into());
        };
        let bundle = editor == Editor::FinalCutPro && result.fields.bool("bundle").unwrap_or(false);
        let name = ix::file_name(&self.title, editor, bundle);
        let ext = if bundle { "fcpxmld" } else { editor.extension() };
        let mut params = json!({"editor": editor.id()});
        if let Some(seq) = self.sequence {
            params["sequence"] = json!(seq);
        }
        if let Some(path) = crate::native_dialogs::browser_export_path(ctx, &name) {
            params["path"] = json!(path);
            if let Err(e) = crate::menus::invoke_command(app, ctx, EXPORT, params) {
                app.ui.status = e;
            }
            return Accepted::Close;
        }
        let request = PickRequest::save("interchange").filter(editor.name(), &[ext]).file_name(name).suggested_extension(ext);
        let ctx = ctx.clone();
        app.pick_ui(request, move |app, picked| {
            let Some(path) = picked.first_path() else { return };
            let mut params = params;
            params["path"] = json!(path.to_string_lossy());
            if let Err(e) = crate::menus::invoke_command(app, &ctx, EXPORT, params) {
                app.ui.status = e;
            }
        });
        Accepted::Close
    }
}

// ------------------------------------------------------------------ the card

/// `app/frame.rs` hook: the card after an import or export, until it is closed.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    take_export(app, ctx);
    import_ended(app);
    crate::hyprcut_online::tick(app, ctx);
    let Some(card) = CARD.lock().unwrap_or_else(PoisonError::into_inner).clone() else { return };
    let pal = crate::hyprcut::palette();
    let mut open = true;
    let mut ok = false;
    egui::Window::new(card.title.as_str())
        .id(egui::Id::unique("hyprcut-interchange-card"))
        .open(&mut open)
        .default_width(560.0)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            if !card.how.is_empty() {
                ui.label(card.how.as_str());
                ui.add_space(6.0);
            }
            if card.lines.is_empty() {
                ui.label(egui::RichText::new(tl!("Everything came across.")).color(pal.soft));
            } else {
                ui.label(egui::RichText::new(tl!("What did not come across, or came across changed:")).color(pal.soft));
                egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    for line in &card.lines {
                        ui.label(format!("•  {line}"));
                    }
                });
            }
            ui.add_space(8.0);
            let b = ui.button(tl!("OK"));
            app.auto.add("hyprcut.interchange.card.ok", b.rect, "OK, close the list of what did not come across");
            // keyboard first (AGENTS rule 21): OK takes the focus when nothing has it, Enter or Escape closes
            if ui.memory(|m| m.focused().is_none()) {
                b.request_focus();
            }
            ok = b.clicked();
        });
    ok |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if !open || ok {
        set_card(None);
    }
}

/// What the card shows, for the control channel and tests.
pub fn card_state() -> Value {
    match CARD.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        Some(c) => json!({"open": true, "title": c.title, "howToOpen": c.how, "lines": c.lines}),
        None => json!({"open": false}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two rows stand in File beside Import… and the Export submenu, not at the menu's foot.
    #[test]
    fn the_rows_stand_beside_import_and_export() {
        let rows = crate::menu_model::shipped();
        let at = |id: &str| rows.iter().position(|r| r.id == id).unwrap_or_else(|| panic!("{id} is not in the menu"));
        assert_eq!(at(IMPORT), at("file.import") + 1);
        let import = &rows[at(IMPORT)];
        assert_eq!((import.path.as_slice(), import.label.as_str()), (&["File".to_string()][..], "Import from Another Editor…"));
        let before = &rows[at(EXPORT) - 1];
        assert_eq!(before.path.get(..2), Some(&["File".to_string(), "Export".to_string()][..]), "Export for Another Editor… follows the Export submenu");
        assert_eq!(rows[at(EXPORT)].path, ["File"]);
    }

    #[test]
    fn the_worker_takes_the_formats_it_reads_by_name() {
        assert!(on_worker("/mnt/a/cut.kdenlive") && on_worker("/mnt/a/cut.FCPXML") && on_worker("/mnt/a/x.prproj"));
        assert!(on_worker("/mnt/a/cut.edl") && on_worker("/mnt/a/cut.AAF") && on_worker("/mnt/a/cut.omf"), "SP-06: every format is read on the worker");
        assert!(!on_worker("/mnt/a/cut.drp"), "a Resolve project is refused by name, before any read");
    }
}
