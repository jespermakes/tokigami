//! Hyprcut: a Premiere project opens from the File menu, and its footage is found (Jesper Makes
//! fork).
//!
//! File > Import, File > Open, the quick pickers and `ui.menu.invoke` with a `.prproj` do not run
//! the import on the UI thread. A worker does every drive job
//! ([`filmcraft_engine::hyprcut_premiere::prepare`]): reads the project, finds the footage, opens
//! it. A card in the middle of the window says how far. The next frame installs the film with no
//! drive call (`hyprcut.premiere.import`, one undo step).
//!
//! Then the footage panel opens whenever something needs a look: each Windows root the import
//! mapped onto a folder, guessed or picked (Change… picks another), and every file still missing,
//! with the path the project saved and why. Find… searches a folder by file name; Change… maps a
//! root onto a folder; both run on a worker too (`hyprcut.premiere.find`) and remember the folder
//! for the project.
//!
//! Hooks: `hyprcut_brand::defer_open` asks [`defer`] first, `hyprcut_brand::tick` and `overlay`
//! call [`tick`] and [`show`], the quick import sends a Premiere project to [`start_import`].

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Align2, FontFamily, FontId, Rect, pos2, vec2};
use filmcraft_engine::hyprcut_premiere::{self as premiere, Finding, Prepared, Progress};
use filmcraft_engine::hyprcut_relink::is_premiere;
use serde_json::{Value, json};

use crate::FilmcraftApp;

const PREMIERE: &str = "hyprcut.premiere.import";
const OTHER: &str = filmcraft_engine::hyprcut_interchange::IMPORT;

enum Ready {
    Import(Box<Prepared>),
    Find(Finding),
}

enum Ask {
    /// `cmd` installs it: `hyprcut.premiere.import`, or `hyprcut.interchange.import` for a film
    /// from any other editor (read by `hyprcut_interchange::prepare_at`).
    Import {
        path: String,
        bin: Option<u64>,
        replace: bool,
        cmd: &'static str,
    },
    Find {
        params: Value,
    },
}

struct Job {
    ask: Ask,
    progress: Arc<Progress>,
    slot: Arc<Mutex<Option<Result<Ready, String>>>>,
}

/// One row of the footage panel's folder list.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub root: String,
    pub folder: String,
    pub picked: bool,
    pub files: u64,
}

/// One missing file.
#[derive(Clone, Debug, PartialEq)]
pub struct Missing {
    pub item: u64,
    pub name: String,
    pub saved: String,
    pub why: String,
}

#[derive(Default)]
struct Panel {
    open: bool,
    /// The Premiere project the film came from (folders are remembered for it).
    project: String,
    linked: u64,
    folders: Vec<Folder>,
    missing: Vec<Missing>,
    /// The folder typed for Find… (filled with a first guess).
    search: String,
    /// The root whose folder is being changed, and the folder typed for it.
    changing: Option<(String, String)>,
    note: String,
}

#[derive(Default)]
struct State {
    job: Option<Job>,
    panel: Panel,
    ctx: Option<egui::Context>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    f(g.get_or_insert_with(State::default))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `hyprcut_brand::defer_open` hook. A menu's File > Import or File > Open of one Premiere project,
/// or the Premiere commands themselves, go to a worker; the answer says so. `None` when this is
/// not ours, or when the caller waits for the result (the control channel's `engine.execute`,
/// which then runs the import in place).
pub fn defer(app: &FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value, menu: bool) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() || !menu || cfg!(target_arch = "wasm32") {
        return None;
    }
    let one = |v: &Value| v.as_str().filter(|p| is_premiere(p)).map(str::to_string);
    let bin = params.get("bin").and_then(Value::as_u64);
    let ask = match id {
        "file.open" => Ask::Import { path: params.get("path").and_then(one)?, bin: None, replace: true, cmd: PREMIERE },
        "file.import" => {
            let paths = params.get("paths").and_then(Value::as_array)?;
            let [path] = paths.as_slice() else { return None };
            Ask::Import { path: one(path)?, bin, replace: params.get("replace").and_then(Value::as_bool).unwrap_or(false), cmd: PREMIERE }
        }
        "hyprcut.premiere.import" => Ask::Import {
            path: params.get("path").and_then(Value::as_str)?.to_string(),
            bin,
            replace: params.get("replace").and_then(Value::as_bool).unwrap_or(false),
            cmd: PREMIERE,
        },
        // a film from another editor that is read the Premiere way (hyprcut_interchange)
        OTHER => {
            let path = params.get("path").and_then(Value::as_str).filter(|p| crate::hyprcut_interchange::on_worker(p))?;
            Ask::Import { path: path.to_string(), bin, replace: false, cmd: OTHER }
        }
        "hyprcut.premiere.find" => Ask::Find { params: params.clone() },
        _ => return None,
    };
    let answer = match &ask {
        Ask::Import { path, .. } => json!({"deferred": true, "path": path}),
        Ask::Find { .. } => json!({"deferred": true}),
    };
    let opens = matches!(&ask, Ask::Import { replace: true, .. });
    match spawn(app, ctx, ask) {
        Ok(()) => {
            if opens && let Some(path) = answer.get("path").and_then(Value::as_str) {
                crate::hyprcut_brand::start_load(app, ctx, path);
            }
            Some(Ok(answer))
        }
        Err(e) => Some(Err(e)),
    }
}

/// `apps/filmcraft/src/main.rs` hook: one Premiere project named on the command line opens as a
/// film, the controlled way (it would otherwise be imported before the window exists).
pub fn as_film(args: (Option<String>, Vec<String>)) -> (Option<String>, Vec<String>) {
    match args {
        (None, media) if crate::hyprcut::enabled() && media.len() == 1 && is_premiere(&media[0]) => (media.into_iter().next(), Vec::new()),
        other => other,
    }
}

/// The quick import's hook: import one Premiere project the controlled way.
pub fn start_import(app: &FilmcraftApp, path: &str, bin: Option<u64>) -> Result<(), String> {
    let ctx = with(|s| s.ctx.clone()).ok_or("not ready")?;
    spawn(app, &ctx, Ask::Import { path: path.to_string(), bin, replace: false, cmd: PREMIERE })
}

fn spawn(app: &FilmcraftApp, ctx: &egui::Context, ask: Ask) -> Result<(), String> {
    if with(|s| s.job.is_some()) {
        return Err(tl!("a Premiere project is still being read").to_string());
    }
    let progress = Arc::new(Progress::default());
    let slot: Arc<Mutex<Option<Result<Ready, String>>>> = Arc::default();
    let (services, pool) = (app.session.services.clone(), app.session.media.clone());
    let data = app.session.persistence.as_ref().map(|p| p.data_dir.clone());
    let project = app.session.project.clone();
    let (p2, s2, wake) = (progress.clone(), slot.clone(), ctx.clone());
    let work: Box<dyn FnOnce() -> Result<Ready, String> + Send> = match &ask {
        Ask::Import { path, cmd, .. } => {
            let path = path.clone();
            if *cmd == OTHER && !is_premiere(&path) {
                let rate = crate::hyprcut_interchange::edl_rate(app, &path); // SP-06: an EDL names no frame rate
                Box::new(move || {
                    filmcraft_engine::hyprcut_interchange::prepare_at(&*services, &pool, data.as_deref(), &path, rate, &p2).map(|p| Ready::Import(Box::new(p)))
                })
            } else {
                Box::new(move || premiere::prepare(&*services, &pool, data.as_deref(), &path, &p2).map(|p| Ready::Import(Box::new(p))))
            }
        }
        Ask::Find { params } => {
            let params = params.clone();
            Box::new(move || premiere::find_prepare(&project, &pool, &*services, &params, &p2).map(Ready::Find))
        }
    };
    std::thread::Builder::new()
        .name("hyprcut-premiere".into())
        .spawn(move || {
            let r = work();
            *lock(&s2) = Some(r);
            wake.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    with(|s| s.job = Some(Job { ask, progress, slot }));
    ctx.request_repaint();
    Ok(())
}

fn strs(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn missing_of(v: &Value) -> Vec<Missing> {
    v.get("missing")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter().map(|m| Missing { item: m["item"].as_u64().unwrap_or(0), name: strs(m, "name"), saved: strs(m, "saved"), why: strs(m, "why") }).collect()
        })
        .unwrap_or_default()
}

/// A first guess for Find…: the folder of the Premiere project.
fn first_search(project: &str) -> String {
    std::path::Path::new(project).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "/mnt".into())
}

/// Per frame (from `hyprcut_brand::tick`): finish a job whose worker is done.
pub fn tick(app: &mut FilmcraftApp, ctx: &egui::Context) {
    with(|s| s.ctx = Some(ctx.clone()));
    let done = with(|s| {
        let ready = lock(&s.job.as_ref()?.slot).take()?;
        s.job.take().map(|j| (j.ask, ready))
    });
    let Some((ask, ready)) = done else {
        if with(|s| s.job.is_some()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        return;
    };
    match (ask, ready) {
        (_, Err(e)) => {
            app.ui.status = e.clone();
            with(|s| s.panel.note = e);
        }
        (Ask::Import { path, bin, replace, cmd }, Ok(Ready::Import(prepared))) => {
            let params = json!({"path": path, "bin": bin, "replace": replace});
            let r = premiere::replay_import(*prepared, || app.session.execute(cmd, params.clone()));
            // the "Imported from ..." card with what did not come across, Premiere included (AGENTS rule 15)
            if let Ok(v) = &r {
                crate::hyprcut_interchange::imported(v);
            }
            match r {
                Ok(v) => {
                    let missing = missing_of(&v);
                    let folders: Vec<Folder> = v["folders"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|f| Folder {
                                    root: strs(f, "root"),
                                    folder: strs(f, "folder"),
                                    picked: f["picked"].as_bool().unwrap_or(false),
                                    files: f["files"].as_u64().unwrap_or(0),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let linked = v["linkedMedia"].as_u64().unwrap_or(0);
                    let what = if cmd == OTHER { strs(&v, "format") } else { tl!("Premiere project").to_string() };
                    app.ui.status = if missing.is_empty() {
                        tlf!("{what} imported: {linked} files found", what = what, linked = linked)
                    } else {
                        tlf!("{what} imported: {linked} files found, {missing} missing", what = what, linked = linked, missing = missing.len())
                    };
                    if app.ui.mode == crate::state::Mode::Import {
                        app.ui.mode = crate::state::Mode::Edit;
                    }
                    let project = strs(&v, "project");
                    let open = !missing.is_empty() || folders.iter().any(|f| !f.picked);
                    with(|s| {
                        s.panel = Panel { open, search: first_search(&project), project, linked, folders, missing, ..Panel::default() };
                    });
                }
                Err(e) => app.ui.status = e.to_string(),
            }
        }
        (Ask::Find { params }, Ok(Ready::Find(finding))) => {
            let r = premiere::replay_find(finding, || app.session.execute("hyprcut.premiere.find", params.clone()));
            match r {
                Ok(v) => {
                    let linked = v["linked"].as_u64().unwrap_or(0);
                    let still = missing_of(&v);
                    let root = params.get("root").and_then(Value::as_str).map(str::to_string);
                    let folder = strs(&params, "folder");
                    app.ui.status = tlf!("{linked} more files found, {missing} still missing", linked = linked, missing = still.len());
                    with(|s| {
                        let p = &mut s.panel;
                        p.linked += linked;
                        let found: std::collections::HashSet<u64> =
                            v["found"].as_array().map(|a| a.iter().filter_map(|f| f["item"].as_u64()).collect()).unwrap_or_default();
                        p.missing.retain(|m| !found.contains(&m.item));
                        for m in &mut p.missing {
                            if let Some(n) = still.iter().find(|n| n.item == m.item) {
                                m.why = n.why.clone();
                            }
                        }
                        if let Some(root) = root {
                            match p.folders.iter_mut().find(|f| f.root.eq_ignore_ascii_case(&root)) {
                                Some(f) => {
                                    f.folder = folder.clone();
                                    f.picked = true;
                                    f.files += linked;
                                }
                                None => p.folders.push(Folder { root, folder, picked: true, files: linked }),
                            }
                            p.changing = None;
                        }
                        p.note = format!("{linked} more found");
                        p.open = true;
                    });
                }
                Err(e) => app.ui.status = e.to_string(),
            }
        }
        _ => {}
    }
}

/// The card while a worker reads, then the footage panel.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let card = with(|s| {
        s.job.as_ref().map(|j| {
            let title = match j.ask {
                Ask::Find { .. } => tl!("finding footage"),
                Ask::Import { cmd: OTHER, .. } => tl!("film from another editor"),
                Ask::Import { .. } => tl!("Premiere project"),
            };
            (j.progress.text(), title)
        })
    });
    if let Some(((text, frac), title)) = card {
        draw_card(app, ctx, title, &text, frac);
    }
    panel(app, ctx);
}

fn draw_card(app: &mut FilmcraftApp, ctx: &egui::Context, title: &str, text: &str, frac: Option<f32>) {
    let pal = crate::hyprcut::palette();
    let screen = ctx.content_rect();
    let card = Rect::from_center_size(screen.center(), vec2(480.0_f32.min(screen.width() - 24.0), 104.0));
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("hyprcut-premiere-card")));
    p.rect_filled(card, 0.0, pal.tile);
    p.rect_stroke(card, 0.0, egui::Stroke::new(2.0, pal.accent), egui::StrokeKind::Outside);
    p.text(pos2(card.min.x + 20.0, card.min.y + 26.0), Align2::LEFT_CENTER, title, FontId::new(16.0, FontFamily::Name("semibold".into())), pal.text);
    p.text(pos2(card.min.x + 20.0, card.min.y + 54.0), Align2::LEFT_CENTER, text, FontId::new(12.0, FontFamily::Proportional), pal.soft);
    let bar = Rect::from_min_max(pos2(card.min.x + 20.0, card.max.y - 16.0), pos2(card.max.x - 20.0, card.max.y - 10.0));
    p.rect_filled(bar, 0.0, pal.well);
    match frac {
        Some(f) => {
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f.clamp(0.0, 1.0), bar.height())), 0.0, pal.accent);
        }
        None => {
            let at = ((ctx.input(|i| i.time) * 0.7).fract() as f32) * (bar.width() - 60.0);
            p.rect_filled(Rect::from_min_size(pos2(bar.min.x + at, bar.min.y), vec2(60.0, bar.height())), 0.0, pal.accent);
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
    app.auto.add("hyprcut.premiere.card", card, &format!("{title}: {text}"));
}

/// What the panel asked for this frame.
enum Act {
    Find(String),
    Browse,
    Change(String),
    Use(String, String),
    BrowseFor(String),
    Close,
}

fn panel(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let busy = with(|s| s.job.is_some());
    let Some(mut acts) = with(|s| {
        let p = &mut s.panel;
        if !p.open {
            return None;
        }
        let mut acts: Vec<Act> = Vec::new();
        let pal = crate::hyprcut::palette();
        let mut open = true;
        egui::Window::new(tl!("Footage of the Premiere project"))
            .id(egui::Id::unique("hyprcut-premiere-panel"))
            .open(&mut open)
            .default_width(620.0)
            .default_height(420.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let total = p.linked as usize + p.missing.len();
                ui.label(egui::RichText::new(tlf!("{linked} of {total} files found", linked = p.linked, total = total)).strong());
                if !p.note.is_empty() {
                    ui.label(egui::RichText::new(&p.note).color(pal.soft));
                }
                if !p.folders.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(tl!("Folders from another computer")).color(pal.soft));
                    for f in &p.folders {
                        ui.horizontal(|ui| {
                            let how = if f.picked { tlf!("picked, {n} files", n = f.files) } else { tlf!("guessed, {n} files", n = f.files) };
                            ui.label(tlf!("{root}  is  {folder}", root = f.root, folder = f.folder));
                            ui.label(egui::RichText::new(how).color(if f.picked { pal.soft } else { pal.warn }));
                            let b = ui.add_enabled(!busy, egui::Button::new(tl!("Change…")));
                            app.auto.add(&format!("hyprcut.premiere.change.{}", f.root), b.rect, &format!("Change… the folder for {}", f.root));
                            if b.clicked() {
                                acts.push(Act::Change(f.root.clone()));
                            }
                        });
                    }
                }
                if let Some((root, folder)) = &mut p.changing {
                    ui.horizontal(|ui| {
                        ui.label(tlf!("{root} is", root = root));
                        let t = ui.add(egui::TextEdit::singleline(folder).desired_width(280.0));
                        app.auto.add("hyprcut.premiere.changeFolder", t.rect, &format!("Folder for {root}"));
                        let browse = ui.add_enabled(!busy, egui::Button::new(tl!("Browse…")));
                        let go = ui.add_enabled(!busy && !folder.trim().is_empty(), egui::Button::new(tl!("Use")));
                        app.auto.add("hyprcut.premiere.changeBrowse", browse.rect, "Browse… for the folder");
                        app.auto.add("hyprcut.premiere.changeUse", go.rect, "Use this folder");
                        if browse.clicked() {
                            acts.push(Act::BrowseFor(root.clone()));
                        }
                        if go.clicked() || (t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                            acts.push(Act::Use(root.clone(), folder.trim().to_string()));
                        }
                    });
                }
                ui.add_space(6.0);
                if p.missing.is_empty() {
                    ui.label(tl!("Nothing is missing."));
                } else {
                    ui.label(egui::RichText::new(tlf!("Missing: {n}", n = p.missing.len())).color(pal.warn));
                    ui.horizontal(|ui| {
                        ui.label(tl!("Find in"));
                        let t = ui.add(egui::TextEdit::singleline(&mut p.search).desired_width(300.0));
                        app.auto.add("hyprcut.premiere.searchFolder", t.rect, "Find in folder");
                        let browse = ui.add_enabled(!busy, egui::Button::new(tl!("Browse…")));
                        let go = ui.add_enabled(!busy && !p.search.trim().is_empty(), egui::Button::new(tl!("Find…")));
                        app.auto.add("hyprcut.premiere.browse", browse.rect, "Browse… for a folder to search");
                        app.auto.add("hyprcut.premiere.find", go.rect, "Find… the missing files in this folder");
                        if browse.clicked() {
                            acts.push(Act::Browse);
                        }
                        if go.clicked() || (t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                            acts.push(Act::Find(p.search.trim().to_string()));
                        }
                    });
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for m in &p.missing {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new(&m.name).color(pal.text));
                                ui.label(egui::RichText::new(&m.why).color(pal.warn));
                            });
                            ui.label(egui::RichText::new(&m.saved).small().color(pal.dim));
                        }
                    });
                }
            });
        if !open {
            acts.push(Act::Close);
        }
        Some(acts)
    }) else {
        return;
    };
    let project = with(|s| s.panel.project.clone());
    for act in acts.drain(..) {
        match act {
            Act::Close => with(|s| s.panel.open = false),
            Act::Change(root) => with(|s| {
                let folder = s.panel.folders.iter().find(|f| f.root == root).map(|f| f.folder.clone()).unwrap_or_default();
                s.panel.changing = Some((root, folder));
            }),
            Act::Find(folder) => run_find(app, ctx, json!({"folder": folder, "project": project})),
            Act::Use(root, folder) => run_find(app, ctx, json!({"folder": folder, "root": root, "project": project})),
            Act::Browse => {
                let at = with(|s| s.panel.search.clone());
                app.pick_ui_file_dialog(crate::native_dialogs::FileDialog::Folder { at: Some(at) }, |_, paths| {
                    if let Some(p) = paths.into_iter().next() {
                        with(|s| s.panel.search = p);
                    }
                });
            }
            Act::BrowseFor(root) => {
                app.pick_ui_file_dialog(crate::native_dialogs::FileDialog::Folder { at: None }, move |_, paths| {
                    if let Some(p) = paths.into_iter().next() {
                        with(|s| s.panel.changing = Some((root, p)));
                    }
                });
            }
        }
    }
}

fn run_find(app: &mut FilmcraftApp, ctx: &egui::Context, params: Value) {
    let items: Vec<u64> = with(|s| s.panel.missing.iter().map(|m| m.item).collect());
    let mut params = params;
    params["items"] = json!(items);
    if let Err(e) = spawn(app, ctx, Ask::Find { params }) {
        app.ui.status = e;
    }
}

/// Whether a worker is reading a Premiere project or searching for footage (for tests and the lab).
pub fn busy() -> bool {
    with(|s| s.job.as_ref().is_some_and(|j| j.progress.stage.load(Ordering::Relaxed) != premiere::STAGE_DONE || lock(&j.slot).is_none()))
}

/// The panel as JSON, for the control channel's `perf.stats`-style reads and the lab.
pub fn panel_state() -> Value {
    with(|s| {
        let p = &s.panel;
        json!({
            "open": p.open,
            "project": p.project,
            "linked": p.linked,
            "folders": p.folders.iter().map(|f| json!({"root": f.root, "folder": f.folder, "picked": f.picked, "files": f.files})).collect::<Vec<_>>(),
            "missing": p.missing.iter().map(|m| json!({"item": m.item, "name": m.name, "saved": m.saved, "why": m.why})).collect::<Vec<_>>(),
            "busy": s.job.is_some(),
        })
    })
}
