//! Fix the colours, on the fix card (Jesper Makes fork, 15 Dec 2026; the card, 17 Dec 2026).
//!
//! "fix the colours" on the colour page (or Clip ▸ Fix the Colours…, or `hyprcut.fixColors.open`)
//! opens the fix card (`hyprcut_fix_card.rs`) and starts two jobs on worker threads: the shot under
//! the playhead is measured and drawn once per look (the tiles), then every footage clip of the film
//! is measured. Before it runs he chooses: take the colour cast off, lift dark shots, also the clips
//! he graded by hand (each a sentence, set as the film last ran with); a look, its strength and four
//! dials (warmth, brightness, contrast, colour); and he may save that as a look of his own under his
//! own name (`hyprcut.fixColors.saveLook`, kept in the data folder for every film, the agent can make
//! one too). Apply to all clips grades them in one `hyprcut.fixColors` command, one undo step; if the
//! measuring is not done yet the card shows it working, step by step, then applies and closes, and
//! one line says what changed. The rules are the engine's (`filmcraft_engine::hyprcut_colorfix`).
//! The UI thread never reads a drive: it only turns the workers' finished pictures into textures.
//! Hooks: the button in `hyprcut_color_page.rs`; the card `hyprcut_fix_card::show`.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use egui::{TextureHandle, TextureOptions, vec2};
use filmcraft_engine::hyprcut_colorfix::{
    Adjust, Choices, LOOKS, Look, MINE, Measured, OPEN, RUN, SWITCHES, Target, choices_for, grade, look, masked, measure, measure_one, own_looks, targets,
    ungraded,
};
use filmcraft_project::{ClipId, ItemId, Project};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The engine command; called with nothing measured it is run on the card (AG-05).
const FIX: &str = "hyprcut.fixColors";

/// The width the tiles are drawn at.
const TILE_W: f32 = 132.0;
/// The card's key.
const KEY: &str = "fixColors";

type Pic = Option<(usize, usize, Vec<u8>)>;

enum Msg {
    /// The film without grades and the preview shot's own fix, for redrawing a tile later.
    Preview(Arc<Project>, Measured),
    /// One picture per choice, in the strip's order: width, height, sRGB RGBA8.
    Tiles(Vec<Pic>),
    /// One tile drawn again with the settings it was drawn at.
    Tile(usize, Setting, Pic),
    Measured(Vec<Measured>),
}

/// What a tile shows: a built-in look at a strength, with the four dials on top, on the fix the
/// switches allow.
#[derive(Clone, Copy)]
struct Setting {
    base: &'static Look,
    strength: f32,
    adjust: Adjust,
    balance: bool,
    lift: bool,
}

impl PartialEq for Setting {
    fn eq(&self, o: &Setting) -> bool {
        self.base.id == o.base.id && self.strength == o.strength && self.adjust == o.adjust && self.balance == o.balance && self.lift == o.lift
    }
}

/// One tile of the strip: a built-in look or one of his own.
struct Choice {
    name: String,
    /// Some for a look of his own: its name as kept on disk.
    own: Option<String>,
    setting: Setting,
}

struct Win {
    choices: Vec<Choice>,
    look: usize,
    /// What will be applied: the chosen tile's look with his strength and dials.
    now: Setting,
    all: bool,
    tiles: Vec<Option<TextureHandle>>,
    /// The setting each tile was last drawn at.
    drawn: Vec<Option<Setting>>,
    drawing: bool,
    /// The strip scrolls to the chosen tile on the next frame (after a save).
    scroll_to: bool,
    tiles_done: bool,
    preview: Option<(Arc<Project>, Measured)>,
    seq: ItemId,
    target: Option<Target>,
    new_name: String,
    measured: Option<Vec<Measured>>,
    total: usize,
    by_hand: usize,
    /// Only these clips (an agent's `clips`), or every target.
    only: Option<Vec<u64>>,
    /// The caller's job when a call started the run (`hyprcut.job.result`).
    job: Option<u64>,
    /// Set by Apply: (when, stopping). The card shows the work until the measuring is in.
    running: Option<(f64, bool)>,
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

static WIN: Mutex<Option<Win>> = Mutex::new(None);

fn choices(app: &FilmcraftApp, balance: bool, lift: bool) -> Vec<Choice> {
    let plain = |base| Setting { base, strength: 100.0, adjust: Adjust::NONE, balance, lift };
    let mut out: Vec<Choice> = LOOKS.iter().map(|l| Choice { name: crate::i18n::t(l.name).to_string(), own: None, setting: plain(l) }).collect();
    for o in own_looks(&app.session) {
        if let Some(base) = look(&o.base) {
            out.push(Choice { name: o.name.clone(), own: Some(o.name), setting: Setting { base, strength: o.strength, adjust: o.adjust, balance, lift } });
        }
    }
    out
}

/// The tile the film's choices name: `mine:NAME` or a built-in id.
fn chosen_index(list: &[Choice], c: &Choices) -> usize {
    let found = match c.look.strip_prefix(MINE) {
        Some(name) => list.iter().position(|x| x.own.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(name))),
        None => list.iter().position(|x| x.own.is_none() && x.setting.base.id == c.look),
    };
    found.unwrap_or(0)
}

/// Opens the card (if it is not open) with the film's choices, and starts the measuring.
pub fn open(app: &mut FilmcraftApp, preview: Option<ClipId>) {
    open_only(app, preview, None);
}

/// [`open`], measuring only the clips `only` names when it is Some.
fn open_only(app: &mut FilmcraftApp, preview: Option<ClipId>, only: Option<Vec<u64>>) {
    if WIN.lock().is_ok_and(|w| w.is_some()) {
        return;
    }
    let Some(seq) = app.session.state.active_sequence else {
        app.ui.status = tl!("Open a sequence first").to_string();
        return;
    };
    let project = app.session.project.clone();
    let Some(q) = project.sequence(seq) else { return };
    let mut list = targets(&project, q);
    if let Some(only) = &only {
        list.retain(|t| only.contains(&t.clip.0));
    }
    if list.is_empty() {
        app.ui.status = if filmcraft_engine::hyprcut_colorfix::locked(&project, q) > 0 {
            tl!("Fix the colours: every camera clip is on a locked track").to_string()
        } else {
            tl!("Fix the colours: no camera clips in this sequence").to_string()
        };
        return;
    }
    let first = preview.and_then(|c| list.iter().find(|t| t.clip == c)).or_else(|| list.first()).copied();
    let provider = app.session.media.provider(project.clone(), app.session.services.clone());
    let (tx, rx) = channel();
    let done = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (film, _) = choices_for(&app.session);
    let choices = choices(app, film.balance, film.lift);
    let at = chosen_index(&choices, &film);
    let settings: Vec<Setting> = choices.iter().map(|c| c.setting).collect();
    let n = choices.len();
    let Some(now) = choices.get(at).map(|c| Setting { strength: film.strength, adjust: film.adjust, ..c.setting }) else { return };
    let win = Win {
        now,
        choices,
        look: at,
        all: film.all,
        tiles: vec![None; n],
        drawn: vec![None; n],
        drawing: false,
        scroll_to: at > 0,
        tiles_done: false,
        preview: None,
        seq,
        target: first,
        new_name: String::new(),
        measured: None,
        total: list.len(),
        by_hand: list.iter().filter(|t| t.by_hand).count(),
        only,
        job: None,
        running: None,
        done: done.clone(),
        stop: stop.clone(),
        tx: tx.clone(),
        rx,
    };
    let spawned = std::thread::Builder::new().name("hyprcut-fix-colors".into()).spawn(move || {
        let bare = Arc::new(ungraded(&project, seq));
        if let Some(t) = first {
            match measure_one(&bare, seq, &t, &provider) {
                Some(m) => {
                    let _ = tx.send(Msg::Preview(bare.clone(), m));
                    let _ = tx.send(Msg::Tiles(settings.iter().map(|s| tile(&bare, seq, &t, &m, *s, &provider)).collect()));
                }
                None => {
                    let _ = tx.send(Msg::Tiles(vec![None; settings.len()]));
                }
            }
        }
        let all = measure(&bare, seq, &list, &provider, &done, &stop);
        let _ = tx.send(Msg::Measured(all));
    });
    match spawned {
        Ok(_) => {
            if let Ok(mut w) = WIN.lock() {
                *w = Some(win);
            }
        }
        Err(e) => app.ui.status = format!("Fix the colours could not start: {e}"),
    }
}

/// Hook (through `hyprcut_fix_card::command`): `hyprcut.fixColors.open` opens the card,
/// `hyprcut.fixColors.run` opens it if need be, takes the choices it names and applies, with the
/// card showing the work while the clips are measured.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    // AG-05: `hyprcut.fixColors` with nothing measured would read every clip in place; with the
    // window open it runs as `run` does, measured on the card's worker
    let unmeasured = id == FIX && params.get("measured").is_none();
    if (id != OPEN && id != RUN && !unmeasured) || !crate::hyprcut::enabled() {
        return None;
    }
    let id = if unmeasured { RUN } else { id };
    let only: Option<Vec<u64>> = params.get("clips").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).collect());
    open_only(app, None, only.clone());
    let Ok(mut guard) = WIN.lock() else { return Some(Err("busy".into())) };
    let Some(w) = guard.as_mut() else {
        return Some(Err(app.ui.status.clone()));
    };
    if id == OPEN {
        return Some(Ok(json!({"open": true, "look": w.choices.get(w.look).map(|c| c.name.clone()), "clips": w.total})));
    }
    if w.running.is_some() {
        return Some(Err(tl!("Fix the colours is already running").to_string()));
    }
    // the choices it names, on top of what the card shows now
    let shown = Choices {
        look: w.choices.get(w.look).map_or(w.now.base.id.to_string(), |c| match &c.own {
            Some(n) => format!("{MINE}{n}"),
            None => c.setting.base.id.to_string(),
        }),
        strength: w.now.strength,
        adjust: w.now.adjust,
        balance: w.now.balance,
        lift: w.now.lift,
        all: w.all,
    };
    let want = match shown.clone().with(RUN, params) {
        Ok(c) => c,
        Err(e) => return Some(Err(e.to_string())),
    };
    if want.look != shown.look {
        let i = chosen_index(&w.choices, &want);
        let found = w.choices.get(i).is_some_and(|c| match (&c.own, want.look.strip_prefix(MINE)) {
            (Some(own), Some(name)) => own.eq_ignore_ascii_case(name),
            (None, None) => c.setting.base.id == want.look,
            _ => false,
        });
        if !found {
            return Some(Err(tlf!("No look called {name}; hyprcut.fixColors.looks lists them.", name = want.look)));
        }
        w.look = i;
        if let Some(c) = w.choices.get(i) {
            w.now = c.setting;
        }
    }
    if params.get("strength").is_some() {
        w.now.strength = want.strength;
    }
    if params.get("adjust").is_some() {
        w.now.adjust = want.adjust;
    }
    w.now.balance = want.balance;
    w.now.lift = want.lift;
    w.all = want.all;
    if only.is_some() {
        w.only = only;
    }
    w.running = Some((ctx.input(|i| i.time), false));
    let job = filmcraft_engine::hyprcut_bg_job::start(FIX);
    w.job = Some(job);
    crate::hyprcut_fix_card::working(true);
    Some(Ok(json!({"running": true, "job": job, "look": w.choices.get(w.look).map(|c| c.name.clone()), "clips": w.total})))
}

/// The shot `t` with its fix `m` and `s` on top, as the monitor shows it.
fn tile(bare: &Project, seq: ItemId, t: &Target, m: &Measured, s: Setting, sources: &dyn filmcraft_render::SourceProvider) -> Pic {
    let q = bare.sequence(seq)?;
    let opts = filmcraft_render::RenderOptions { scale: TILE_W / q.settings.width.max(1) as f32, ..Default::default() };
    let mut p = bare.clone();
    let it = p.sequence_mut(seq)?.find_item_mut(t.clip)?.1;
    it.effects.push(grade(&masked(*m, s.balance, s.lift), s.base, s.strength / 100.0, s.adjust)?);
    let img = filmcraft_render::render_clip(&p, seq, t.clip, t.at, opts, sources)?;
    Some((img.w, img.h, img.over_black_rgba8()))
}

fn texture(ctx: &egui::Context, i: usize, pic: Pic) -> Option<TextureHandle> {
    let (pw, ph, px) = pic?;
    let image = egui::ColorImage::from_rgba_unmultiplied([pw, ph], &px);
    Some(ctx.load_texture(format!("hyprcut-fix-colors-{i}"), image, TextureOptions::LINEAR))
}

/// One dial: a slider from -100 to 100 that reads 0 in the middle.
fn dial(app: &mut FilmcraftApp, ui: &mut egui::Ui, value: &mut f32, id: &str, label: &str) {
    let r = ui.add(egui::Slider::new(value, -100.0..=100.0).step_by(1.0).fixed_decimals(0).text(label));
    app.auto.add_response(id, &r, label);
}

/// Take the workers' messages.
fn drain(w: &mut Win, ctx: &egui::Context) {
    loop {
        match w.rx.try_recv() {
            Ok(Msg::Preview(bare, m)) => w.preview = Some((bare, m)),
            Ok(Msg::Tiles(pics)) => {
                for (i, pic) in pics.into_iter().enumerate() {
                    if let (Some(slot), Some(d)) = (w.tiles.get_mut(i), w.drawn.get_mut(i)) {
                        *slot = texture(ctx, i, pic);
                        *d = w.choices.get(i).map(|c| c.setting);
                    }
                }
                w.tiles_done = true;
            }
            Ok(Msg::Tile(i, s, pic)) => {
                if let (Some(tex), Some(slot), Some(d)) = (texture(ctx, i, pic), w.tiles.get_mut(i), w.drawn.get_mut(i)) {
                    *slot = Some(tex);
                    *d = Some(s);
                }
                w.drawing = false;
            }
            Ok(Msg::Measured(m)) => w.measured = Some(m),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                if w.measured.is_none() {
                    w.measured = Some(Vec::new());
                }
                w.tiles_done = true;
                w.drawing = false;
                break;
            }
        }
    }
}

/// Draws the card while it is open, and applies the choice.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let Ok(mut guard) = WIN.lock() else { return };
    let Some(w) = guard.as_mut() else { return };
    drain(w, ctx);
    if w.measured.is_none() || !w.tiles_done || w.drawing {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let name = w.choices.get(w.look).map_or(String::new(), |c| c.name.clone());
    let now = ctx.input(|i| i.time);

    // ------------------------------------------------------------------ while it works
    if let Some((started, stopping)) = w.running {
        if w.measured.is_some() && !stopping {
            let took = now - started;
            let (params, name, job) = (apply_params(w), name, w.job);
            *guard = None;
            drop(guard);
            crate::hyprcut_fix_card::working(false);
            let answer = app.session.execute("hyprcut.fixColors", params).map_err(|e| e.to_string());
            if let Some(job) = job {
                filmcraft_engine::hyprcut_bg_job::finish(job, answer.clone());
            }
            let line = match answer {
                Ok(done) => said(&done, &name),
                Err(e) => tlf!("Fix the colours failed, nothing changed: {e}", e = e),
            };
            crate::hyprcut_fix_card::done(app, ctx, KEY, tl!("The colours are fixed"), line, took);
            return;
        }
        let measured = w.done.load(Ordering::Relaxed);
        let texts = vec![
            crate::hyprcut_fix_card::count(w.total, tl!("Measuring 1 camera clip"), tlf!("Measuring {n} camera clips", n = w.total)),
            tlf!("Grading them with {look}, one undo step", look = name),
        ];
        let steps = crate::hyprcut_fix_card::steps_at(texts, 0);
        let line = if stopping {
            tl!("stopping, nothing will change").to_string()
        } else {
            tlf!("clip {n} of {total}", n = (measured + 1).min(w.total), total = w.total)
        };
        let fraction = Some(measured as f32 / w.total.max(1) as f32);
        let time = crate::hyprcut_fix_card::time_line(now - started, fraction);
        let lead = tlf!("{look} on every camera clip, each fixed on its own first.", look = name);
        let (stop, rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Fixing the colours"), &lead, |ui| {
            crate::hyprcut_fix_card::steps(ctx, ui, KEY, &steps, &line, fraction, &time);
            let other = if stopping { (tl!("Stopping…"), "hyprcut.fixColors.stop") } else { (tl!("Stop"), "hyprcut.fixColors.stop") };
            crate::hyprcut_fix_card::buttons(app, ui, None, other).1
        });
        crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Fixing the colours"), &format!("{lead} {line} {time}"));
        if stopping && w.measured.is_some() {
            if let Some(job) = w.job {
                filmcraft_engine::hyprcut_bg_job::finish(job, Err("stopped; nothing changed".into()));
            }
            *guard = None;
            drop(guard);
            crate::hyprcut_fix_card::working(false);
            crate::hyprcut_fix_card::done(app, ctx, KEY, tl!("Fix the colours stopped"), tl!("Stopped; nothing changed.").to_string(), now - started);
        } else if stop && !stopping {
            w.stop.store(true, Ordering::Relaxed);
            w.running = Some((started, true));
        }
        return;
    }

    // ------------------------------------------------------------------ before: the choices
    let mut apply = false;
    let mut cancel = false;
    let mut save = false;
    let mut delete = false;
    let mut switched: Vec<(&str, bool)> = Vec::new();
    let pal = crate::hyprcut::palette();
    let lead = tl!("Every clip is measured and fixed on its own first. Then one look goes on all of them, so a dark shed and a sunny field end up one film.");
    let (_, rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Fix the colours"), lead, |ui| {
        ui.label(egui::RichText::new(tl!("The fix, clip by clip")).strong().color(pal.text));
        ui.add_space(6.0);
        for (key, sentence) in SWITCHES {
            let (value, why) = match key {
                "balance" => (&mut w.now.balance, None),
                "lift" => (&mut w.now.lift, None),
                _ => (&mut w.all, (w.by_hand == 0).then_some(tl!("you have graded none by hand"))),
            };
            let shown =
                if key == "all" && w.by_hand > 0 { format!("{} ({})", crate::i18n::t(sentence), w.by_hand) } else { crate::i18n::t(sentence).to_string() };
            let r = crate::hyprcut_fix_card::switch(app, ui, value, &format!("color.fixColors.choice.{key}"), &shown, why);
            if r.changed() {
                switched.push((key, *value));
            }
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new(tl!("The look on top")).strong().color(pal.text));
        ui.add_space(4.0);
        // a solid scroll bar under the strip, not one floating over the look names
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        egui::ScrollArea::horizontal().id_salt("hyprcut-fix-colors-strip").show(ui, |ui| {
            ui.horizontal(|ui| {
                for i in 0..w.choices.len() {
                    let Some(c) = w.choices.get(i) else { continue };
                    let (cname, own) = (c.name.clone(), c.own.clone());
                    let on = w.look == i;
                    let resp = ui
                        .vertical(|ui| {
                            let resp = match w.tiles.get(i).and_then(Option::as_ref) {
                                Some(tex) => {
                                    let size = tex.size_vec2() * (TILE_W / tex.size_vec2().x.max(1.0));
                                    ui.add(egui::Button::image(egui::Image::new((tex.id(), size))).selected(on))
                                }
                                None => {
                                    let text = if w.tiles_done { tl!("(no picture)") } else { tl!("Drawing…") };
                                    ui.add_sized(vec2(TILE_W, TILE_W * 9.0 / 16.0), egui::Button::new(text).selected(on))
                                }
                            };
                            let resp = crate::hyprcut_widgets::accessible_name(resp, cname.clone());
                            let shown = if own.is_some() { format!("• {cname}") } else { cname.clone() };
                            ui.label(egui::RichText::new(shown).size(12.0).color(if on { pal.text } else { pal.dim }));
                            resp
                        })
                        .inner;
                    let id = match &own {
                        Some(_) => format!("color.fixColors.look.mine.{}", i + 1 - LOOKS.len()),
                        None => format!("color.fixColors.look.{}", c.setting.base.id),
                    };
                    app.auto.add_response(&id, &resp, &cname);
                    if on && w.scroll_to {
                        resp.scroll_to_me(Some(egui::Align::Center));
                        w.scroll_to = false;
                    }
                    if resp.clicked() && w.look != i {
                        w.look = i;
                        // a look of his own brings its strength and dials; a built-in keeps what he has set
                        let keep = (w.now.balance, w.now.lift);
                        w.now = match own {
                            Some(_) => c.setting,
                            None => Setting { base: c.setting.base, ..w.now },
                        };
                        (w.now.balance, w.now.lift) = keep;
                    }
                }
            });
        });
        let about = match w.choices.get(w.look) {
            Some(Choice { own: Some(_), setting, .. }) => tlf!("Your own look, made from {base}.", base = crate::i18n::t(setting.base.name)),
            _ => crate::i18n::t(w.now.base.about).to_string(),
        };
        ui.label(egui::RichText::new(about).size(12.5).color(pal.soft));
        ui.add_space(8.0);

        ui.label(egui::RichText::new(tl!("Make it your own")).strong().color(pal.text));
        ui.spacing_mut().slider_width = 300.0;
        let s = ui.add(egui::Slider::new(&mut w.now.strength, 0.0..=100.0).step_by(1.0).fixed_decimals(0).suffix(" %").text(tl!("Strength of the look")));
        app.auto.add_response("color.fixColors.strength", &s, tl!("Strength of the look"));
        dial(app, ui, &mut w.now.adjust.warmth, "color.fixColors.dial.warmth", tl!("Warmth: cooler or warmer"));
        dial(app, ui, &mut w.now.adjust.brightness, "color.fixColors.dial.brightness", tl!("Brightness: darker or brighter"));
        dial(app, ui, &mut w.now.adjust.contrast, "color.fixColors.dial.contrast", tl!("Contrast: softer or harder"));
        dial(app, ui, &mut w.now.adjust.colour, "color.fixColors.dial.colour", tl!("Colour: less or more"));
        ui.horizontal(|ui| {
            let label = tl!("Reset the dials");
            let r = ui.add_enabled(w.now.adjust != Adjust::NONE || w.now.strength != 100.0, egui::Button::new(label));
            app.auto.add_response("color.fixColors.resetDials", &r, label);
            if r.clicked() {
                w.now.adjust = Adjust::NONE;
                w.now.strength = 100.0;
            }
            ui.label(egui::RichText::new(tl!("The chosen picture redraws when you let go.")).size(12.0).color(pal.dim));
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let hint = tl!("Name for your own look");
            let field = ui.add(egui::TextEdit::singleline(&mut w.new_name).hint_text(hint).desired_width(220.0).char_limit(40));
            app.auto.add_response("color.fixColors.saveName", &field, hint);
            let label = tl!("Save as my own look");
            let r = ui.add_enabled(!w.new_name.trim().is_empty(), egui::Button::new(label));
            app.auto.add_response("color.fixColors.save", &r, label);
            save = r.clicked() || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !w.new_name.trim().is_empty());
            if w.choices.get(w.look).is_some_and(|c| c.own.is_some()) {
                let label = tl!("Delete this look");
                let r = ui.button(label);
                app.auto.add_response("color.fixColors.delete", &r, label);
                delete = r.clicked();
            }
        });
        ui.add_space(10.0);
        let n = w.done.load(Ordering::Relaxed);
        let line = match &w.measured {
            Some(m) => crate::hyprcut_fix_card::count(
                w.total,
                tl!("The camera clip is measured, ready."),
                tlf!("{n} of {total} camera clips measured, ready.", n = m.len(), total = w.total),
            ),
            None => tlf!("Measuring the camera clips while you choose: {n} of {total}", n = n, total = w.total),
        };
        ui.label(egui::RichText::new(line).size(12.5).color(pal.soft));
        ui.add_space(3.0);
        let fraction = w.measured.as_ref().map_or(n as f32 / w.total.max(1) as f32, |_| 1.0);
        crate::hyprcut_fix_card::bar(ui, Some(fraction), now);
        let main = (tl!("Apply to all clips"), "color.fixColors.apply", true);
        (apply, cancel) = crate::hyprcut_fix_card::buttons(app, ui, Some(main), (tl!("Cancel"), "color.fixColors.cancel"));
    });
    crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Fix the colours"), lead);

    if !switched.is_empty() {
        let mut p = json!({});
        for (key, on) in &switched {
            p[*key] = json!(on);
        }
        // the registered command keeps it for this film, as an agent would set it
        if let Err(e) = app.session.execute("hyprcut.fixColors.choices", p) {
            app.ui.status = tlf!("The choice was not kept: {e}", e = e);
        }
        // every tile shows the fix as it now is
        if switched.iter().any(|(k, _)| *k != "all") {
            redraw_all(app, w);
        }
    }

    // the chosen tile follows the strength and dials, once he lets go of a slider
    let still = ctx.dragged_id().is_none();
    if still
        && !w.drawing
        && w.drawn.get(w.look).is_some_and(|d| d.is_some_and(|d| d != w.now))
        && let (Some((bare, m)), Some(target)) = (w.preview.clone(), w.target)
    {
        let (i, s, seq, tx) = (w.look, w.now, w.seq, w.tx.clone());
        let provider = app.session.media.provider(app.session.project.clone(), app.session.services.clone());
        let spawned = std::thread::Builder::new().name("hyprcut-fix-colors-tile".into()).spawn(move || {
            let _ = tx.send(Msg::Tile(i, s, tile(&bare, seq, &target, &m, s, &provider)));
        });
        w.drawing = spawned.is_ok();
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    if save {
        save_look(app, w);
    }
    if delete && let Some(name) = w.choices.get(w.look).and_then(|c| c.own.clone()) {
        match app.session.execute("hyprcut.fixColors.deleteLook", json!({"name": name})) {
            Ok(_) => {
                let i = w.look;
                w.choices.remove(i);
                w.tiles.remove(i);
                w.drawn.remove(i);
                w.look = 0;
                w.now = Setting { base: w.choices.first().map_or(&LOOKS[0], |c| c.setting.base), ..w.now };
                app.ui.status = tlf!("Deleted your own look: {name}.", name = name);
            }
            Err(e) => app.ui.status = tlf!("Could not delete the look: {e}", e = e),
        }
    }

    if apply {
        // the measuring may still run: the card shows it working and applies when it is in
        w.running = Some((now, false));
        crate::hyprcut_fix_card::working(true);
        ctx.request_repaint();
    } else if cancel {
        w.stop.store(true, Ordering::Relaxed);
        *guard = None;
    }
}

/// Every tile drawn again on a worker, with the switches as they now are.
fn redraw_all(app: &FilmcraftApp, w: &mut Win) {
    for c in &mut w.choices {
        c.setting.balance = w.now.balance;
        c.setting.lift = w.now.lift;
    }
    let (Some((bare, m)), Some(target)) = (w.preview.clone(), w.target) else { return };
    let settings: Vec<Setting> = w.choices.iter().map(|c| c.setting).collect();
    let (seq, tx) = (w.seq, w.tx.clone());
    let provider = app.session.media.provider(app.session.project.clone(), app.session.services.clone());
    let spawned = std::thread::Builder::new().name("hyprcut-fix-colors-tiles".into()).spawn(move || {
        let _ = tx.send(Msg::Tiles(settings.iter().map(|s| tile(&bare, seq, &target, &m, *s, &provider)).collect()));
    });
    w.drawing = spawned.is_ok();
}

fn save_look(app: &mut FilmcraftApp, w: &mut Win) {
    let name = w.new_name.trim().to_string();
    let a = w.now.adjust;
    let r = app.session.execute(
        "hyprcut.fixColors.saveLook",
        json!({"name": name, "base": w.now.base.id, "strength": w.now.strength,
               "adjust": {"warmth": a.warmth, "brightness": a.brightness, "contrast": a.contrast, "colour": a.colour}}),
    );
    match r {
        Ok(_) => {
            let tex = w.tiles.get(w.look).cloned().flatten();
            let drawn = w.drawn.get(w.look).copied().flatten();
            match w.choices.iter().position(|c| c.own.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(&name))) {
                Some(i) => {
                    if let (Some(c), Some(t), Some(d)) = (w.choices.get_mut(i), w.tiles.get_mut(i), w.drawn.get_mut(i)) {
                        c.setting = w.now;
                        *t = tex;
                        *d = drawn;
                    }
                    w.look = i;
                }
                None => {
                    w.choices.push(Choice { name: name.clone(), own: Some(name.clone()), setting: w.now });
                    w.tiles.push(tex);
                    w.drawn.push(drawn);
                    w.look = w.choices.len() - 1;
                }
            }
            w.new_name.clear();
            w.scroll_to = true;
            app.ui.status = tlf!("Saved your own look: {name}. It is in Fix the colours in every film.", name = name);
        }
        Err(e) => app.ui.status = tlf!("Could not save the look: {e}", e = e),
    }
}

/// The `hyprcut.fixColors` call for what the card shows now.
fn apply_params(w: &Win) -> Value {
    let s = w.now;
    let measured: Vec<_> = w
        .measured
        .iter()
        .flatten()
        .map(|m| json!({"clip": m.clip.0, "temperature": m.temperature, "tint": m.tint, "exposure": m.exposure, "balanced": m.balanced}))
        .collect();
    let look = match w.choices.get(w.look).and_then(|c| c.own.clone()) {
        Some(own) => format!("{MINE}{own}"),
        None => s.base.id.to_string(),
    };
    let a = s.adjust;
    let mut params = json!({"look": look, "strength": s.strength, "all": w.all, "balance": s.balance, "lift": s.lift, "measured": measured,
           "adjust": {"warmth": a.warmth, "brightness": a.brightness, "contrast": a.contrast, "colour": a.colour}});
    if let Some(only) = &w.only {
        params["clips"] = json!(only);
    }
    params
}

/// What Fix the Colours did, in one line.
fn said(done: &serde_json::Value, name: &str) -> String {
    let n = |k: &str| done[k].as_u64().unwrap_or(0);
    let mut out =
        crate::hyprcut_fix_card::count(n("changed"), &tlf!("{look} on 1 clip.", look = name), tlf!("{look} on {n} clips.", look = name, n = n("changed")));
    if n("keptColour") > 0 {
        out += " ";
        out += &crate::hyprcut_fix_card::count(
            n("keptColour"),
            tl!("1 had nothing white to balance on and kept its colour."),
            tlf!("{n} had nothing white to balance on and kept their colour.", n = n("keptColour")),
        );
    }
    if n("skippedByHand") > 0 {
        out += " ";
        out += &crate::hyprcut_fix_card::count(
            n("skippedByHand"),
            tl!("1 graded by hand was left alone."),
            tlf!("{n} graded by hand were left alone.", n = n("skippedByHand")),
        );
    }
    if n("lockedSkipped") > 0 {
        out += " ";
        out += &crate::hyprcut_fix_card::count(
            n("lockedSkipped"),
            tl!("1 on a locked track was left alone."),
            tlf!("{n} on locked tracks were left alone.", n = n("lockedSkipped")),
        );
    }
    if n("unmeasured") > 0 {
        out += " ";
        out += &crate::hyprcut_fix_card::count(
            n("unmeasured"),
            tl!("1 could not be measured (no picture) and was left alone."),
            tlf!("{n} could not be measured (no picture) and were left alone.", n = n("unmeasured")),
        );
    }
    out + " " + tl!("Ctrl+Z undoes it.")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One clip is "1 clip" and "was", never "1 clips" or "were"; two are clips.
    #[test]
    fn one_clip_is_said_as_one_and_two_as_many() {
        let each = |n: u64| serde_json::json!({"changed": n, "keptColour": n, "skippedByHand": n, "unmeasured": n});
        let one = said(&each(1), "Warm");
        assert!(!one.contains("clips") && !one.contains(" were ") && !one.contains("their"), "{one}");
        assert!(said(&each(2), "Warm").contains("clips"));
    }
}
