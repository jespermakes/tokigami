//! The Record page: the teleprompter that runs a voice-over session. The design is
//! `design/vo-recorder/` (six screens, Jesper picked it on 16 Dec 2026); the session itself, its
//! commands and its checks are `filmcraft_engine::hyprcut_record`.
//!
//! - a `Record` tab after Color in the top bar opens the page; the start card shows the script, the
//!   chapters and where the takes go;
//! - Space starts: the window goes full screen, grey with big white text, a count-in, then one line
//!   at a time, read twice, moving on by itself after 1.2 s of quiet;
//! - the keys are taken before the editor sees them while the page is open
//!   ([`take_keys`], in `raw_input_hook`), so Space never starts playback under it.
//!
//! - on the cards, L listens back to the chapter (its last good take per line, the line shown big),
//!   and on the chapter-done card a list of the chapter's lines picks one to read twice again
//!   (Up/Down, Enter); S on the start card picks another script when the box has more than one.
//!
//! - with no script in the film's box (or H on the start card) the intro card says what the page is
//!   for and brings a script in: P picks a `.md` or `.txt` (copied into the box's `script` folder),
//!   Ctrl+V pastes one, O opens the script folder. An unsaved film is offered a save first.
//!
//! Hooks: `app.rs` (`take_keys`), `app/frame.rs` (`tick`, the body, `overlay`), `header.rs` (the
//! tab), `hyprcut_color.rs` (Color and Edit hand over to it).

use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;
use crate::state::Mode;

/// Whether the Record page is the page in use.
pub fn on(app: &FilmcraftApp) -> bool {
    crate::hyprcut::enabled() && app.ui.mode == Mode::Edit && app.session.hyprcut_record.page_open
}

/// A take is being read: the page owns the whole screen.
fn live(app: &FilmcraftApp) -> bool {
    use filmcraft_engine::hyprcut_record::Phase;
    on(app) && matches!(app.session.hyprcut_record.phase, Phase::CountIn | Phase::Take | Phase::Paused)
}

/// The chapter is played back: the listening covers the window (not full screen).
fn listening(app: &FilmcraftApp) -> bool {
    on(app) && app.session.hyprcut_record.phase == filmcraft_engine::hyprcut_record::Phase::Listen
}

thread_local! {
    /// The line the chapter-done card's list points at (0-based). Only where the highlight sits:
    /// reading the line again goes through `record.redo`.
    static CURSOR: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn cursor(lines: usize) -> usize {
    CURSOR.with(|c| c.get()).min(lines.saturating_sub(1))
}

fn set_cursor(at: usize) {
    CURSOR.with(|c| c.set(at));
}

/// The script after the one in use, in the box's list (S on the start card).
fn next_script(r: &filmcraft_engine::hyprcut_record::Recorder) -> Option<String> {
    if r.candidates.len() < 2 {
        return None;
    }
    let i = r.candidates.iter().position(|c| *c == r.script_path).map_or(0, |i| i + 1);
    r.candidates.get(i % r.candidates.len()).cloned()
}

fn run(app: &mut FilmcraftApp, cmd: &str, p: Value) {
    if let Err(e) = app.session.execute(cmd, p) {
        app.session.hyprcut_record.error = e.to_string();
    }
}

/// Opens or closes the page (the tab, Esc on a card, another mode tab).
pub fn set_open(app: &mut FilmcraftApp, open: bool) {
    if app.session.hyprcut_record.page_open != open {
        if open {
            app.set_mode(Mode::Edit);
            app.stop();
            if fake_mic() {
                app.session.voiceover.input = Some(Box::new(fake_readings()));
            }
        }
        run(app, "record.page", json!({"open": open}));
    }
}

/// Lab only (the test machine has no mic): `HYPRCUT_RECORD_FAKE_MIC=1` reads made-up lines, 3.5 s of
/// voice then 2 s of room, in real time, so the page can be watched hidden.
fn fake_mic() -> bool {
    std::env::var_os("HYPRCUT_RECORD_FAKE_MIC").is_some()
}

fn fake_readings() -> filmcraft_engine::voiceover::SyntheticInput {
    let rate = 48_000usize;
    let mut v = Vec::with_capacity(rate * 6 * 120);
    for i in 0..rate * 4 {
        v.push(0.002 * ((i * 7919 % 1000) as f32 / 500.0 - 1.0));
    }
    for _ in 0..120 {
        for i in 0..rate * 7 / 2 {
            let env = ((i as f32 / rate as f32) * 3.0).sin().abs() * 0.3 + 0.05;
            v.push(env * (i as f32 * 2.0 * std::f32::consts::PI * 170.0 / rate as f32).sin());
        }
        for i in 0..rate * 2 {
            v.push(0.002 * ((i * 7919 % 1000) as f32 / 500.0 - 1.0));
        }
    }
    filmcraft_engine::voiceover::SyntheticInput::new(filmcraft_engine::voiceover::Synthetic::Buffer(vec![v]))
}

fn last_pump() -> egui::Id {
    egui::Id::unique("hyprcut-record-last-pump")
}

fn state(app: &mut FilmcraftApp) -> Value {
    app.session.execute("record.state", json!({})).unwrap_or(Value::Null)
}

// ----------------------------------------------------------------------------------- the keys

/// Hook, `raw_input_hook`: while the page is open its keys go to the session and nowhere else.
pub fn take_keys(app: &mut FilmcraftApp, raw: &mut egui::RawInput) {
    take_events(app, &mut raw.events);
}

/// The same for input injected through the control door, which reaches the pass and not the hook:
/// hook in `app.rs` before the editor's shortcuts run.
pub fn before_shortcuts(app: &mut FilmcraftApp, ctx: &egui::Context) {
    take_injected(app, ctx);
}

fn take_injected(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !on(app) {
        return;
    }
    let mut events = ctx.input_mut(|i| std::mem::take(&mut i.events));
    take_events(app, &mut events);
    ctx.input_mut(|i| i.events = events);
}

fn take_events(app: &mut FilmcraftApp, events: &mut Vec<egui::Event>) {
    use filmcraft_engine::hyprcut_record::Phase;
    if !on(app) {
        return;
    }
    let mut asked: Vec<(&'static str, Value)> = Vec::new();
    let mut close = false;
    let phase = app.session.hyprcut_record.phase;
    let chapters = app.session.hyprcut_record.script.chapters.len();
    let chapter = app.session.hyprcut_record.chapter + 1;
    let lines = app.session.hyprcut_record.script.chapters.get(chapter - 1).map_or(0, |c| c.lines.len());
    let at = cursor(lines);
    let mut moved = at;
    let shared = !filmcraft_engine::hyprcut_box::shared_state(app.session.path.as_deref()).is_null(); // film folder
    let mut move_film = false;
    let script = next_script(&app.session.hyprcut_record);
    let heard = {
        let ls = &app.session.hyprcut_record.listen;
        ls.takes.get(ls.current()).map_or(1, |t| t.line + 1)
    };
    let intro = phase == Phase::Empty || app.session.hyprcut_record.intro;
    let mut pick = false;
    events.retain(|e| {
        // Ctrl+V on the intro card: the clipboard's text becomes the script
        if let egui::Event::Paste(text) = e {
            if !intro || !matches!(phase, Phase::Empty | Phase::Ready) {
                return true;
            }
            asked.push(("record.paste", json!({"text": text})));
            return false;
        }
        let egui::Event::Key { key, pressed, repeat, modifiers, .. } = e else { return true };
        if modifiers.ctrl || modifiers.command || modifiers.alt {
            return true;
        }
        let ours = match (phase, key) {
            (Phase::Empty, Key::M) => shared,
            (Phase::Empty, Key::P | Key::O) => !shared,
            (Phase::Ready, Key::P | Key::H) => true,
            (Phase::Listen, Key::Space | Key::Escape | Key::L | Key::R | Key::ArrowLeft | Key::ArrowRight) => true,
            (Phase::Ready | Phase::ChapterDone, Key::L) => true,
            (Phase::Ready, Key::S) => script.is_some(),
            (Phase::CountIn | Phase::Take | Phase::Paused, Key::Space | Key::R | Key::ArrowLeft | Key::ArrowRight | Key::K | Key::Escape) => true,
            (Phase::Ready | Phase::ChapterDone, Key::Space | Key::Enter | Key::T | Key::Escape | Key::ArrowUp | Key::ArrowDown) => true,
            (Phase::Ready | Phase::ChapterDone, k) => digit(*k).is_some(),
            (Phase::MicTest, Key::Space | Key::Enter | Key::T | Key::Escape) => true,
            (Phase::Empty, Key::Space | Key::Enter | Key::Escape) => true,
            _ => false,
        };
        if !ours {
            return true;
        }
        // the list moves on a held arrow too
        if *pressed && phase == Phase::ChapterDone && matches!(key, Key::ArrowUp | Key::ArrowDown) {
            moved = if *key == Key::ArrowUp { moved.saturating_sub(1) } else { (moved + 1).min(lines.saturating_sub(1)) };
            return false;
        }
        if *pressed && !*repeat {
            match (phase, key) {
                (Phase::Empty, Key::M) => move_film = true,
                (Phase::Empty | Phase::Ready, Key::P) => pick = true,
                (Phase::Empty, Key::O) => asked.push(("record.folder", json!({}))),
                (Phase::Ready, Key::H) => asked.push(("record.intro", json!({}))),
                (Phase::Ready, Key::Escape | Key::Space | Key::Enter) if intro => asked.push(("record.intro", json!({"open": false}))),
                (Phase::Listen, Key::ArrowLeft) => asked.push(("record.listen", json!({"line": heard.saturating_sub(1).max(1)}))),
                (Phase::Listen, Key::ArrowRight) => asked.push(("record.listen", json!({"line": heard + 1}))),
                (Phase::Listen, Key::R) => {
                    asked.push(("record.listenStop", json!({})));
                    asked.push(("record.redo", json!({"line": heard})));
                    moved = heard - 1;
                }
                (Phase::Listen, _) => asked.push(("record.listenStop", json!({}))),
                (_, Key::L) => asked.push(("record.listen", json!({}))),
                (_, Key::S) => asked.push(("record.open", json!({"script": script.clone()}))),
                (Phase::ChapterDone, Key::Enter) => asked.push(("record.redo", json!({"line": moved + 1}))),
                (Phase::CountIn | Phase::Take | Phase::Paused, Key::Space) => asked.push(("record.pause", json!({}))),
                (Phase::CountIn | Phase::Take | Phase::Paused, Key::R) => asked.push(("record.again", json!({}))),
                (Phase::CountIn | Phase::Take | Phase::Paused, Key::ArrowLeft) => asked.push(("record.back", json!({}))),
                (Phase::CountIn | Phase::Take | Phase::Paused, Key::ArrowRight) => asked.push(("record.skip", json!({}))),
                (Phase::CountIn | Phase::Take | Phase::Paused, Key::K) => asked.push(("record.keep", json!({}))),
                (_, Key::Escape) if matches!(phase, Phase::CountIn | Phase::Take | Phase::Paused | Phase::MicTest) => asked.push(("record.stop", json!({}))),
                (_, Key::Escape) => close = true,
                (Phase::Empty, _) => asked.push(("record.open", json!({}))),
                (_, Key::Space | Key::Enter) => asked.push(("record.start", json!({}))),
                (_, Key::T) => asked.push(("record.test", json!({}))),
                (_, Key::ArrowUp) if chapter > 1 => asked.push(("record.chapter", json!({"n": chapter - 1}))),
                (_, Key::ArrowDown) if chapter < chapters => asked.push(("record.chapter", json!({"n": chapter + 1}))),
                (_, k) => {
                    if let Some(n) = digit(*k).filter(|n| *n <= chapters) {
                        asked.push(("record.chapter", json!({"n": n})));
                    }
                }
            }
        }
        false
    });
    set_cursor(moved);
    for (cmd, p) in asked {
        if cmd == "record.paste" && p["text"].as_str().is_some_and(|t| t.trim().is_empty()) {
            app.session.hyprcut_record.error = "the clipboard has no text: copy the script first".into();
            continue;
        }
        run(app, cmd, p);
    }
    if pick {
        pick_script(app);
    }
    if move_film {
        let _ = crate::hyprcut_box::ask_move(app); // film folder: the card says where it goes
    }
    if close {
        set_open(app, false);
    }
}

/// P or the button: the file picker, then `record.import` copies the chosen file into the box.
fn pick_script(app: &mut FilmcraftApp) {
    let dialog = crate::native_dialogs::FileDialog::open_file("Script", &["md", "txt"]);
    app.pick_ui_file_dialog(dialog, |app, paths| {
        if let Some(path) = paths.first() {
            run(app, "record.import", json!({"path": path}));
        }
    });
}

fn digit(k: Key) -> Option<usize> {
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].iter().position(|d| *d == k).map(|i| i + 1)
}

// ----------------------------------------------------------------------------------- the frame

fn was_full() -> egui::Id {
    egui::Id::unique("hyprcut-record-fullscreen")
}

/// Hook at the start of the pass: read the mic, collect the workers' answers, go full screen while
/// a chapter is read and back after.
pub fn tick(app: &mut FilmcraftApp, ctx: &egui::Context) {
    use filmcraft_engine::hyprcut_record::Phase;
    take_injected(app, ctx);
    let r = &app.session.hyprcut_record;
    let busy = r.live() || matches!(r.phase, Phase::Loading | Phase::Listen) || r.pending_writes > 0 || r.waiting_on_folder();
    if r.page_open && !on(app) {
        // another mode was chosen from the menu or a key: the page lets go
        set_open(app, false);
    }
    if busy {
        let now = ctx.input(|i| i.time);
        let last = ctx.data(|d| d.get_temp::<f64>(last_pump())).unwrap_or(now);
        ctx.data_mut(|d| d.insert_temp(last_pump(), now));
        // a live mic answers what it has; the lab's made-up one is asked for the time that passed
        let p = if fake_mic() { json!({"frames": ((now - last).clamp(0.0, 0.5) * 48_000.0) as u64}) } else { json!({}) };
        let _ = app.session.execute("record.pump", p);
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
    if let Some(dir) = app.session.hyprcut_record.folder_ready.take() {
        craft::ui::runtime::open::request_open(ctx, craft::ui::runtime::open::OpenRequest::File(dir.into()));
    }
    play_listening(app, ctx);
    let full = live(app);
    let was = ctx.data(|d| d.get_temp::<bool>(was_full())).unwrap_or(false);
    if full != was {
        ctx.data_mut(|d| d.insert_temp(was_full(), full));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(full));
    }
}

fn listen_out() -> egui::Id {
    egui::Id::unique("hyprcut-record-listen-out")
}

/// The listening's sound: once its takes are read in, they play on the editor's audio output (the
/// way the Text to Speech preview plays), and the output stops when the listening ends. No output
/// (the lab, a missing device): the lines move on the clock and the screen says so.
fn play_listening(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let audio = if listening(app) { app.session.hyprcut_record.listen.audio.clone() } else { None };
    let want = audio.as_ref().map_or(0, |a| std::sync::Arc::as_ptr(a) as usize);
    let have = ctx.data(|d| d.get_temp::<usize>(listen_out())).unwrap_or(0);
    if want == have {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(listen_out(), want));
    if have != 0
        && let Some(out) = app.audio.as_mut()
    {
        out.stop();
    }
    let Some(a) = audio else { return };
    if app.playback.playing {
        app.stop();
    }
    app.release_scrub_output();
    let Some(out) = app.audio.as_mut() else {
        app.session.hyprcut_record.message = "no sound output: the lines move on the clock (Settings > Audio Hardware)".into();
        return;
    };
    let rate = out.sample_rate().max(1);
    out.stop();
    if let Err(e) = out.start(Box::new(move |buf: &mut [f32], ch: usize| a.fill(buf, ch, rate))) {
        app.session.hyprcut_record.message = format!("no sound: {e} · the lines move on the clock");
    }
}

struct Look {
    bg: Color32,
    panel: Color32,
    line: Color32,
    text: Color32,
    soft: Color32,
    dim: Color32,
    faint: Color32,
    accent: Color32,
    blue: Color32,
    ok: Color32,
    warn: Color32,
    red: Color32,
}

fn look() -> Look {
    let p = crate::hyprcut::palette();
    Look {
        bg: p.desk,
        panel: p.tile,
        line: p.raise,
        text: p.text,
        soft: p.soft,
        dim: p.dim,
        faint: crate::hyprcut::mix(p.desk, p.dim, 0.55),
        accent: crate::hyprcut_brand::SEAL_RED,
        blue: p.blue,
        ok: p.voice,
        warn: p.fx,
        red: p.warn,
    }
}

fn mono(size: f32) -> FontId {
    Tokens::mono(size)
}

fn text_w(ctx: &egui::Context, s: &str, f: &FontId) -> f32 {
    ctx.fonts_mut(|fo| fo.layout_no_wrap(s.to_string(), f.clone(), Color32::WHITE).size().x)
}

/// Draws the page's cards in `body` when the Record tab is in use. False: the caller draws the rest.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, body: Rect) -> bool {
    if !on(app) {
        return false;
    }
    let l = look();
    ui.painter().rect_filled(body, 0.0, l.bg);
    let st = state(app);
    if live(app) || listening(app) {
        // the overlay covers the window; keep the body quiet under it
        return true;
    }
    card(app, ui, body, &st, &l);
    true
}

fn row(p: &egui::Painter, y: f32, (x0, x1): (f32, f32), k: &str, v: &str, vc: Color32, l: &Look) {
    p.text(pos2(x0, y), Align2::LEFT_TOP, k, mono(17.0), l.dim);
    p.text(pos2(x1, y), Align2::LEFT_TOP, v, mono(17.0), vc);
}

/// A button of the card: an outline (or the seal red fill for the one primary button) with its key.
/// What a card button says and does.
struct Btn<'a> {
    label: &'a str,
    key: &'a str,
    primary: bool,
    id: &'a str,
}

fn button(app: &mut FilmcraftApp, ui: &mut egui::Ui, at: Pos2, b: Btn<'_>, l: &Look) -> (f32, bool) {
    let Btn { label, key, primary, id } = b;
    let f = if primary { Tokens::semibold(19.0) } else { mono(17.0) };
    let kf = mono(14.0);
    let w = text_w(ui.ctx(), label, &f) + if key.is_empty() { 0.0 } else { text_w(ui.ctx(), key, &kf) + 26.0 } + 40.0;
    let r = Rect::from_min_size(at, vec2(w, 50.0));
    let resp = ui.interact(r, egui::Id::unique(("hc-record", id)), Sense::click());
    app.auto.add(&format!("record.{id}"), r, label);
    let resp = crate::hyprcut_widgets::accessible_name(resp, label);
    let p = ui.painter();
    if primary {
        p.rect_filled(r, 0.0, l.accent);
    } else {
        p.rect_stroke(r, 0.0, Stroke::new(1.0, if resp.hovered() { l.soft } else { l.line }), StrokeKind::Inside);
    }
    let fg = if primary {
        crate::hyprcut_brand::INK_ON_SEAL_RED
    } else if resp.hovered() {
        l.text
    } else {
        l.soft
    };
    p.text(pos2(r.min.x + 20.0, r.center().y), Align2::LEFT_CENTER, label, f.clone(), fg);
    if !key.is_empty() {
        let kx = r.min.x + 20.0 + text_w(ui.ctx(), label, &f) + 12.0;
        let kr = Rect::from_min_size(pos2(kx, r.center().y - 12.0), vec2(text_w(ui.ctx(), key, &kf) + 14.0, 24.0));
        p.rect_filled(kr, 3.0, if primary { Color32::from_black_alpha(50) } else { l.panel });
        p.text(kr.center(), Align2::CENTER_CENTER, key, kf, fg);
    }
    (w, resp.clicked())
}

fn card(app: &mut FilmcraftApp, ui: &mut egui::Ui, body: Rect, st: &Value, l: &Look) {
    let phase = st["phase"].as_str().unwrap_or("empty").to_string();
    let w = 1180.0_f32.min(body.width() - 80.0);
    let chapters = st["chapters"].as_array().cloned().unwrap_or_default();
    let shown = chapters.len().min(9);
    let scripts = if st["candidates"].as_array().map_or(0, Vec::len) > 1 { 36.0 } else { 0.0 };
    let listed = st["lineTakes"].as_array().map_or(0, Vec::len).min(LIST_ROWS) as f32;
    let intro = phase == "empty" || st["intro"] == true;
    let h = match phase.as_str() {
        _ if intro => intro_height(),
        "chapterDone" => 470.0 + 64.0 + listed * 40.0,
        "loading" => 300.0,
        _ => 430.0 + scripts + shown as f32 * 46.0,
    };
    let c = Rect::from_center_size(body.center(), vec2(w, h.min(body.height() - 40.0)));
    let p = ui.painter().clone();
    p.rect_filled(c, 0.0, l.panel);
    p.rect_stroke(c, 0.0, Stroke::new(1.0, l.line), StrokeKind::Inside);
    let x0 = c.min.x + 52.0;
    let x1 = x0 + 230.0;
    let y = c.min.y + 44.0;
    let film = app.session.project.name.clone();
    let err = st["error"].as_str().unwrap_or("").to_string();
    let msg = st["message"].as_str().unwrap_or("").to_string();
    let cx = Card { c, x0, x1, y, w, film, err, msg, chapters, phase: phase.clone(), shown };
    match phase.as_str() {
        _ if intro => card_intro(app, ui, cx, st, l),
        "loading" => card_waiting(app, ui, cx, l),
        "chapterDone" => card_done(app, ui, cx, st, l),
        _ => card_ready(app, ui, cx, st, l),
    }
}

/// What every card shares: its frame, the two columns, the first line, the facts of the state.
struct Card {
    c: Rect,
    x0: f32,
    x1: f32,
    y: f32,
    w: f32,
    film: String,
    err: String,
    msg: String,
    chapters: Vec<Value>,
    phase: String,
    shown: usize,
}

fn card_waiting(app: &mut FilmcraftApp, ui: &mut egui::Ui, cx: Card, l: &Look) {
    let Card { c, x0, mut y, w, film, err, phase, .. } = cx;
    let p = ui.painter().clone();
    p.text(pos2(x0, y), Align2::LEFT_TOP, format!("{film} · VO"), mono(42.0), l.text);
    y += 70.0;
    let msg = app.session.hyprcut_record.message.clone();
    let line = if !err.is_empty() {
        err.clone()
    } else if msg.is_empty() || phase != "loading" {
        "reading the script…".to_string()
    } else {
        format!("{msg}…")
    };
    let g = p.layout(line, mono(18.0), if err.is_empty() { l.dim } else { l.warn }, w - 104.0);
    p.galley(pos2(x0, y), g, l.dim);
    let _ = c;
}

/// The intro card's layout (lab: `HYPRCUT_RECORD_INTRO=b` draws the two-column one).
fn two_columns() -> bool {
    std::env::var("HYPRCUT_RECORD_INTRO").is_ok_and(|v| v == "b")
}

fn intro_height() -> f32 {
    if two_columns() { 720.0 } else { 790.0 }
}

/// What the page is for, in three steps.
const STEPS: [(&str, &str); 3] = [
    ("bring in the script", "everything you want to say, as a .md or .txt file"),
    ("press start and read", "one line at a time, big. each line twice. it moves on by itself after 1.2 s of quiet"),
    ("every take is checked", "clipped, too quiet or cut short and it asks again. each take is saved as its own WAV next to the film, lined up for the edit"),
];

/// What it reads, under the ways in.
const FORMAT: &str = "## heading = a chapter · each paragraph becomes lines on screen · a copy goes in the box's script folder, the original stays put";

/// The card that says what the page is for: no script in the box yet, an unsaved film, or H.
fn card_intro(app: &mut FilmcraftApp, ui: &mut egui::Ui, cx: Card, st: &Value, l: &Look) {
    let Card { c, x0, x1, mut y, w, film, err, msg, .. } = cx;
    // the card's right edge, not `x1` (the second column, where the link once sat on the title)
    let right = intro_right(c);
    crate::hyprcut_site::record_card(app, ui, right, y); // SITE-1: how recording works
    let p = ui.painter().clone();
    let saved = st["saved"] == true;
    let has_script = st["phase"] != "empty";
    let inner = w - 104.0;
    // the title stops short of the "how it works" link in the top right, cut with "…" when long
    let room = title_room(&p, right - x0);
    p.galley(pos2(x0, y), title_galley(&p, format!("{} · VO", film.to_lowercase()), room, l.text), l.text);
    y += 66.0;
    let lead = format!(
        "this is where you record the voice-over for {}. bring in a script with everything you want to say, press start and read what the screen says. that's the whole job.",
        film.to_lowercase()
    );
    let cols = two_columns();
    let left_w = if cols { inner * 0.56 } else { inner };
    let g = p.layout(lead, mono(19.0), l.soft, left_w);
    let lead_h = g.size().y;
    p.galley(pos2(x0, y), g, l.soft);
    y += lead_h + 34.0;
    let steps_top = y;
    for (i, (head, body)) in STEPS.iter().enumerate() {
        p.text(pos2(x0, y), Align2::LEFT_TOP, format!("{}", i + 1), mono(19.0), l.accent);
        p.text(pos2(x0 + 36.0, y), Align2::LEFT_TOP, *head, mono(19.0), l.text);
        let g = p.layout(body.to_string(), mono(16.0), l.dim, left_w - 36.0);
        let bh = g.size().y;
        p.galley(pos2(x0 + 36.0, y + 28.0), g, l.dim);
        y += 28.0 + bh + 22.0;
    }
    // the ways in: under the steps, or in their own column on the right
    let ways = if cols { pos2(x0 + left_w + 48.0, steps_top - lead_h - 34.0) } else { pos2(x0, y + 4.0) };
    // where it stands, and the buttons
    let shared = st["shared"]["words"].as_str().map(str::to_string); // film folder: no box folders in a shared folder
    let (status, sc) = if let Some(words) = &shared {
        (words.clone(), l.warn)
    } else if !err.is_empty() {
        (err.clone(), l.red)
    } else if has_script {
        (format!("the script is in: {}", short(&script_name(st), 60)), l.ok)
    } else if !saved {
        ("this film isn't saved yet, so it has no box: nowhere to put the script or the takes. save it first.".to_string(), l.warn)
    } else if st["phase"] == "loading" {
        (if msg.is_empty() { "reading the script…".to_string() } else { format!("{msg}…") }, l.dim)
    } else {
        ("no script in this box yet. bring one in:".to_string(), l.warn)
    };
    let mut wy = ways.y;
    if cols {
        p.text(pos2(ways.x, wy), Align2::LEFT_TOP, "bring in a script", mono(19.0), l.text);
        wy += 40.0;
    }
    let sg = p.layout(status, mono(17.0), sc, if cols { inner - left_w - 48.0 } else { inner });
    let sh = sg.size().y;
    p.galley(pos2(ways.x, wy), sg, sc);
    wy += sh + 18.0;
    let ctx = ui.ctx().clone();
    // two columns: the facts go under the steps; one column: under the ways in
    if cols {
        intro_facts(app, &p, (x0, x1, inner), y + 8.0, st, l);
    }
    if has_script || !saved || shared.is_some() {
        let after = wy + 76.0;
        if !cols {
            intro_facts(app, &p, (x0, x1, inner), after, st, l);
        }
    }
    if has_script {
        let (_, got) = button(app, ui, pos2(ways.x, wy), Btn { label: "Got it", key: "space", primary: true, id: "introClose" }, l);
        if got {
            run(app, "record.intro", json!({"open": false}));
        }
        return;
    }
    if shared.is_some() {
        let (w1, go) = button(app, ui, pos2(ways.x, wy), Btn { label: tl!("Move Film into Its Own Folder"), key: "M", primary: true, id: "moveFilm" }, l);
        let (_, back) = button(app, ui, pos2(ways.x + w1 + 14.0, wy), Btn { label: "Back to Edit", key: "esc", primary: false, id: "close" }, l);
        if go {
            let _ = crate::hyprcut_box::ask_move(app);
        }
        if back {
            set_open(app, false);
        }
        return;
    }
    if !saved {
        let (w1, save) = button(app, ui, pos2(ways.x, wy), Btn { label: "Save the film", key: "ctrl+s", primary: true, id: "save" }, l);
        let (_, back) = button(app, ui, pos2(ways.x + w1 + 14.0, wy), Btn { label: "Back to Edit", key: "esc", primary: false, id: "close" }, l);
        if save && let Err(e) = crate::menus::invoke(app, &ctx, "file.save", json!({})) {
            app.session.hyprcut_record.error = e;
        }
        if back {
            set_open(app, false);
        }
        return;
    }
    let mut x = ways.x;
    let mut by = wy;
    let mut put = |app: &mut FilmcraftApp, ui: &mut egui::Ui, b: Btn<'_>| {
        let (bw, hit) = button(app, ui, pos2(x, by), b, l);
        if cols {
            by += 64.0;
        } else {
            x += bw + 14.0;
        }
        hit
    };
    let pick = put(app, ui, Btn { label: "Pick a script file", key: "P", primary: true, id: "pick" });
    let paste = put(app, ui, Btn { label: "Paste it", key: "ctrl+v", primary: false, id: "paste" });
    let folder = put(app, ui, Btn { label: "Open the script folder", key: "O", primary: false, id: "folder" });
    let back = if cols { false } else { put(app, ui, Btn { label: "Back to Edit", key: "esc", primary: false, id: "close" }) };
    let note_y = if cols { by + 4.0 } else { by + 66.0 };
    let g = p.layout(FORMAT.to_string(), mono(15.0), l.dim, if cols { inner - left_w - 48.0 } else { inner });
    let note_h = g.size().y;
    p.galley(pos2(ways.x, note_y), g, l.dim);
    if !cols {
        intro_facts(app, &p, (x0, x1, inner), note_y + note_h + 26.0, st, l);
    }
    if pick {
        pick_script(app);
    }
    if paste {
        // the window reads the clipboard and answers with a Paste event, which `take_events` takes
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }
    if folder {
        run(app, "record.folder", json!({}));
    }
    if back {
        set_open(app, false);
    }
    let _ = c;
}

/// The right edge of the intro card's text: the card's own edge less its 52 px margin, the
/// mirror of `x0`.
fn intro_right(c: Rect) -> f32 {
    c.max.x - 52.0
}

/// The width the intro's title may take on a card `width` wide: all of it but the "how it works"
/// link in the top right (`hyprcut_site::record_card`, 12 pt words, an arrow and 8 px of pad) and a gap.
fn title_room(p: &egui::Painter, width: f32) -> f32 {
    let link = p.layout_no_wrap(format!("{} ↗", tl!("how it works")), Tokens::ui(12.0), Color32::WHITE).size().x + 8.0;
    (width - link - 32.0).max(80.0)
}

/// The title on one line no wider than `room`, its end cut with "…" when it does not fit.
fn title_galley(p: &egui::Painter, text: String, room: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text, mono(40.0), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    p.layout_job(job)
}

/// The facts under the intro: the box, where the takes go, the mic, the keys. Answers the bottom.
fn intro_facts(app: &FilmcraftApp, p: &egui::Painter, (x0, x1, inner): (f32, f32, f32), mut fy: f32, st: &Value, l: &Look) -> f32 {
    let saved = st["saved"] == true;
    let box_dir = st["box"].as_str().filter(|b| !b.is_empty()).map(str::to_string).or_else(|| {
        let f = st["scriptFolder"].as_str().unwrap_or("");
        std::path::Path::new(f).parent().map(|b| b.to_string_lossy().into_owned())
    });
    p.line_segment([pos2(x0, fy), pos2(x0 + inner, fy)], Stroke::new(1.0, l.line));
    fy += 22.0;
    match box_dir.filter(|_| saved) {
        Some(b) => {
            let what = if st["shared"].is_null() { "the film's project folder" } else { "shared with other files: not a box" };
            row(p, fy, (x0, x1), "the box", &format!("{} · {what}", elide_path(&b, 48)), l.blue, l);
            fy += 32.0;
            let takes = filmcraft_engine::hyprcut_record::out_dir(std::path::Path::new(&b)); // film folder: the box's own layout
            if st["shared"].is_null() {
                row(p, fy, (x0, x1), "takes go to", &elide_path(&takes.to_string_lossy(), 62), l.text, l);
            } else {
                row(p, fy, (x0, x1), "takes go to", tl!("nowhere yet: the film needs a folder of its own"), l.warn, l);
            }
        }
        None => {
            row(p, fy, (x0, x1), "the box", "none yet: a film gets its box, its project folder, when it is saved", l.warn, l);
            fy += 32.0;
            row(p, fy, (x0, x1), "takes go to", "the box's sound/vo/raw, one WAV per take", l.text, l);
        }
    }
    fy += 32.0;
    let dev = {
        let vo = &app.session.prefs.voice_over;
        let d = if vo.source.is_empty() { app.session.prefs.audio_hardware.default_input.clone() } else { vo.source.clone() };
        if d.is_empty() { "the default input".to_string() } else { d }
    };
    row(p, fy, (x0, x1), "mic", &format!("{dev} · Settings › Voice-over picks another"), l.text, l);
    fy += 32.0;
    row(p, fy, (x0, x1), "keys", "space start · R again · ← back · → skip · K keep · esc stop", l.text, l);
    fy + 32.0
}

fn script_name(st: &Value) -> String {
    std::path::Path::new(st["scriptPath"].as_str().unwrap_or("")).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

fn card_done(app: &mut FilmcraftApp, ui: &mut egui::Ui, cx: Card, st: &Value, l: &Look) {
    let Card { c, x0, x1, mut y, err, msg, chapters, .. } = cx;
    let p = ui.painter().clone();
    let n = st["chapter"].as_u64().unwrap_or(1);
    p.text(pos2(x0, y), Align2::LEFT_TOP, format!("Chapter {n} is in"), mono(42.0), l.text);
    y += 62.0;
    let mins = st["chapterSeconds"].as_f64().unwrap_or(0.0);
    p.text(
        pos2(x0, y),
        Align2::LEFT_TOP,
        format!("{} lines, {} takes, {}:{:02} recorded", st["lines"], st["chapterTakes"], (mins / 60.0) as u64, (mins % 60.0) as u64),
        mono(18.0),
        l.dim,
    );
    y += 56.0;
    row(&p, y, (x0, x1), "clean takes", &st["chapterGood"].to_string(), l.text, l);
    y += 38.0;
    row(&p, y, (x0, x1), "asked again", &st["chapterAsked"].to_string(), l.text, l);
    y += 38.0;
    row(&p, y, (x0, x1), "you kept", &format!("{} by hand (K)", st["chapterKept"]), l.text, l);
    y += 38.0;
    let files = format!("{}/ch{:02}/", st["outDir"].as_str().unwrap_or(""), n);
    row(&p, y, (x0, x1), "files", &elide_path(&files, 62), l.blue, l);
    y += 38.0;
    let saving = st["pendingWrites"].as_u64().unwrap_or(0);
    let (t, col) = if !err.is_empty() {
        (err.clone(), l.red)
    } else if saving > 0 {
        (format!("saving {saving} takes…"), l.warn)
    } else {
        ("every take is on the drive".into(), l.ok)
    };
    row(&p, y, (x0, x1), "saved", &t, col, l);
    y += 64.0;
    line_list(app, ui, (x0, y, c.width() - 104.0), st, l);
    let by = c.max.y - 90.0;
    let next = (n as usize) < chapters.len();
    let mut x = x0;
    if next {
        let title = chapters.get(n as usize).and_then(|c| c["title"].as_str()).unwrap_or("");
        let label = format!("Next · {}", short(&title.to_lowercase(), 34));
        let (w, go) = button(app, ui, pos2(x, by), Btn { label: &label, key: "space", primary: true, id: "next" }, l);
        if go {
            run(app, "record.start", json!({}));
        }
        x += w + 14.0;
    }
    let (w, hear) = button(app, ui, pos2(x, by), Btn { label: "Listen back", key: "L", primary: false, id: "listen" }, l);
    if hear {
        run(app, "record.listen", json!({}));
    }
    x += w + 14.0;
    let (_, done) = button(app, ui, pos2(x, by), Btn { label: "Done for today", key: "esc", primary: !next, id: "done" }, l);
    if done {
        set_open(app, false);
    }
    if !err.is_empty() || !msg.is_empty() {
        let (t, col) = if err.is_empty() { (msg, l.dim) } else { (err, l.red) };
        p.text(pos2(x0, c.max.y + 18.0), Align2::LEFT_TOP, t, mono(16.0), col);
    }
}

/// Rows of the redo list shown at once.
const LIST_ROWS: usize = 6;

/// The chapter's lines with their takes; the highlighted one (Up/Down) is read twice again with
/// Enter, or with a click on its row.
fn line_list(app: &mut FilmcraftApp, ui: &mut egui::Ui, (x0, mut y, w): (f32, f32, f32), st: &Value, l: &Look) {
    let rows = st["lineTakes"].as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        return;
    }
    let p = ui.painter().clone();
    p.text(pos2(x0, y - 30.0), Align2::LEFT_TOP, "read a line again", mono(17.0), l.dim);
    p.text(pos2(x0 + w, y - 30.0), Align2::RIGHT_TOP, "↑ ↓ pick · enter reads it twice", mono(15.0), l.faint);
    let at = cursor(rows.len());
    let first = at.saturating_sub(LIST_ROWS / 2).min(rows.len().saturating_sub(LIST_ROWS));
    for (i, rw) in rows.iter().enumerate().skip(first).take(LIST_ROWS) {
        let r = Rect::from_min_size(pos2(x0, y), vec2(w, 40.0));
        let resp = ui.interact(r, egui::Id::unique(("hc-record-line", i)), Sense::click());
        let text = rw["text"].as_str().unwrap_or("");
        app.auto.add(&format!("record.line.{}", i + 1), r, text);
        let sel = i == at;
        if sel {
            p.rect_filled(r, 0.0, l.line);
            p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), 0.0, l.accent);
        } else {
            p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, l.line));
        }
        let good = rw["good"].as_u64().unwrap_or(0);
        let takes = rw["takes"].as_u64().unwrap_or(0);
        let tc = if sel || resp.hovered() { l.text } else { l.soft };
        p.text(pos2(r.min.x + 16.0, r.center().y), Align2::LEFT_CENTER, format!("{:>3}", i + 1), mono(16.0), if sel { l.accent } else { l.dim });
        p.text(pos2(r.min.x + 70.0, r.center().y), Align2::LEFT_CENTER, short(text, 82), mono(16.0), tc);
        let (word, col) = match (good, takes) {
            (_, 0) => ("not read".to_string(), l.dim),
            (g, t) if g >= 2 => (format!("{g} good · {t} takes"), l.ok),
            (g, t) => (format!("{g} good · {t} takes"), l.warn),
        };
        p.text(pos2(r.max.x - 12.0, r.center().y), Align2::RIGHT_CENTER, word, mono(15.0), col);
        if resp.clicked() {
            set_cursor(i);
            run(app, "record.redo", json!({"line": i + 1}));
        }
        y += 40.0;
    }
}

fn card_ready(app: &mut FilmcraftApp, ui: &mut egui::Ui, cx: Card, st: &Value, l: &Look) {
    let Card { c, x0, x1, mut y, w, film, err, msg, chapters, phase, shown, .. } = cx;
    let p = ui.painter().clone();
    let title =
        st["title"].as_str().and_then(|t| t.split(',').next()).map(str::trim).filter(|t| !t.is_empty()).map(|t| short(t, 40)).unwrap_or_else(|| film.clone());
    p.text(pos2(x0, y), Align2::LEFT_TOP, format!("{title} · VO"), mono(40.0), l.text);
    y += 60.0;
    let lines: u64 = chapters.iter().filter_map(|c| c["lines"].as_u64()).sum();
    let script = std::path::Path::new(st["scriptPath"].as_str().unwrap_or("")).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let words = app.session.hyprcut_record.script.chapters.iter().flat_map(|c| &c.lines).map(|l| l.split_whitespace().count()).sum::<usize>();
    p.text(
        pos2(x0, y),
        Align2::LEFT_TOP,
        format!("{script} · {} chapters, {lines} lines, about {} min read", chapters.len(), words / 156 + 1),
        mono(17.0),
        l.dim,
    );
    y += 50.0;
    let candidates = st["candidates"].as_array().cloned().unwrap_or_default();
    if candidates.len() > 1 {
        let path = st["scriptPath"].as_str().unwrap_or("");
        let at = candidates.iter().position(|c| c.as_str() == Some(path)).map_or(1, |i| i + 1);
        row(&p, y, (x0, x1), "script", &format!("{script} · {at} of {} in the box · S picks another · P brings one in", candidates.len()), l.text, l);
        y += 36.0;
    }
    row(&p, y, (x0, x1), "records to", &elide_path(st["outDir"].as_str().unwrap_or(""), 62), l.blue, l);
    y += 36.0;
    row(&p, y, (x0, x1), "each line", "read twice, one WAV per take, named by chapter, line and take", l.text, l);
    y += 36.0;
    let dev = {
        let vo = &app.session.prefs.voice_over;
        let d = if vo.source.is_empty() { app.session.prefs.audio_hardware.default_input.clone() } else { vo.source.clone() };
        if d.is_empty() { "the default input".to_string() } else { d }
    };
    if phase == "micTest" {
        let peak = st["takePeak"].as_f64().unwrap_or(0.0) as f32;
        let (t, col) = mic_verdict(peak, l);
        row(&p, y, (x0, x1), "mic", &format!("{dev} · {t}"), col, l);
        meter(&p, Rect::from_min_size(pos2(x1, y + 30.0), vec2(420.0, 8.0)), st["level"].as_f64().unwrap_or(0.0) as f32, peak, l);
    } else {
        row(&p, y, (x0, x1), "mic", &format!("{dev} · T tests the level"), l.text, l);
    }
    y += 36.0;
    row(&p, y, (x0, x1), "moves on", "by itself after 1.2 s of quiet", l.text, l);
    y += 52.0;
    let cur = st["chapter"].as_u64().unwrap_or(1) as usize;
    let first = cur.saturating_sub(1).saturating_sub(shown / 2).min(chapters.len().saturating_sub(shown));
    for (i, ch) in chapters.iter().enumerate().skip(first).take(shown) {
        let r = Rect::from_min_size(pos2(x0, y), vec2(w - 104.0, 46.0));
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, l.line));
        let resp = ui.interact(r, egui::Id::unique(("hc-record-ch", i)), Sense::click());
        app.auto.add(&format!("record.chapter.{}", i + 1), r, ch["title"].as_str().unwrap_or(""));
        let on = i + 1 == cur;
        let (status, sc) = if ch["done"].as_bool().unwrap_or(false) {
            ("done".to_string(), l.ok)
        } else if on || ch["started"].as_bool().unwrap_or(false) {
            (format!("from line {}", ch["firstOpen"]), if on { l.text } else { l.dim })
        } else {
            ("not yet".to_string(), l.dim)
        };
        let tc = if on {
            l.text
        } else if resp.hovered() {
            l.soft
        } else {
            l.dim
        };
        p.text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, format!("{}", i + 1), mono(18.0), if on { l.accent } else { l.dim });
        p.text(pos2(r.min.x + 40.0, r.center().y), Align2::LEFT_CENTER, short(&ch["title"].as_str().unwrap_or("").to_lowercase(), 60), mono(18.0), tc);
        p.text(pos2(r.max.x - 270.0, r.center().y), Align2::LEFT_CENTER, format!("{} lines", ch["lines"]), mono(18.0), l.dim);
        p.text(pos2(r.max.x - 150.0, r.center().y), Align2::LEFT_CENTER, status, mono(18.0), sc);
        if resp.clicked() {
            run(app, "record.chapter", json!({"n": i + 1}));
        }
        y += 46.0;
    }
    let by = c.max.y - 90.0;
    let label = if phase == "micTest" { "Start".to_string() } else { format!("Start chapter {cur}") };
    let (w1, go) = button(app, ui, pos2(x0, by), Btn { label: &label, key: "space", primary: true, id: "start" }, l);
    let mut x = x0 + w1 + 14.0;
    let heard = chapters.get(cur - 1).is_some_and(|c| c["started"].as_bool().unwrap_or(false));
    let mut hear = false;
    if heard && phase != "micTest" {
        let (w, h) = button(app, ui, pos2(x, by), Btn { label: "Listen back", key: "L", primary: false, id: "listen" }, l);
        hear = h;
        x += w + 14.0;
    }
    let (w2, test) =
        button(app, ui, pos2(x, by), Btn { label: if phase == "micTest" { "End mic test" } else { "Mic test" }, key: "T", primary: false, id: "test" }, l);
    let (w3, back) = button(app, ui, pos2(x + w2 + 14.0, by), Btn { label: "Back to Edit", key: "esc", primary: false, id: "close" }, l);
    let (_, what) = button(app, ui, pos2(x + w2 + w3 + 28.0, by), Btn { label: "What is this", key: "H", primary: false, id: "intro" }, l);
    if what {
        run(app, "record.intro", json!({"open": true}));
    }
    if hear {
        run(app, "record.listen", json!({}));
    }
    if go {
        run(app, "record.start", json!({}));
    }
    if test {
        run(app, "record.test", json!({}));
    }
    if back {
        set_open(app, false);
    }
    if !err.is_empty() || !msg.is_empty() {
        let (t, col) = if err.is_empty() { (msg, l.dim) } else { (err, l.red) };
        p.text(pos2(x0, c.max.y + 18.0), Align2::LEFT_TOP, t, mono(16.0), col);
    }
}

fn mic_verdict(peak: f32, l: &Look) -> (String, Color32) {
    let db = 20.0 * peak.max(1e-6).log10();
    if peak >= 0.999 {
        ("clipping: turn the gain down".into(), l.red)
    } else if db > -3.0 {
        (format!("{db:.0} dB peak: a little hot, turn it down a touch"), l.warn)
    } else if db < -24.0 {
        (format!("{db:.0} dB peak: too quiet, closer or more gain"), l.warn)
    } else {
        (format!("{db:.0} dB peak: good"), l.ok)
    }
}

/// A long path with its middle left out, so its drive and its last folders show.
fn elide_path(path: &str, n: usize) -> String {
    let len = path.chars().count();
    if len <= n {
        return path.to_string();
    }
    let head: String = path.chars().take(n / 3).collect();
    let tail: String = path.chars().skip(len - (n - n / 3 - 1)).collect();
    format!("{head}…{tail}")
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

/// The level bar: green, then yellow from -9 dB, red from -3 dB; the take's peak as a tick.
fn meter(p: &egui::Painter, r: Rect, level: f32, peak: f32, l: &Look) {
    p.rect_filled(r, 0.0, l.line);
    let pos = |v: f32| {
        let db = 20.0 * v.max(1e-6).log10();
        ((db + 60.0) / 60.0).clamp(0.0, 1.0)
    };
    let fill = pos(level);
    for (a, b, c) in [(0.0, 0.85, l.ok), (0.85, 0.95, l.warn), (0.95, 1.0, l.red)] {
        if fill > a {
            let seg = Rect::from_min_max(pos2(r.min.x + r.width() * a, r.min.y), pos2(r.min.x + r.width() * fill.min(b), r.max.y));
            p.rect_filled(seg, 0.0, c);
        }
    }
    let x = r.min.x + r.width() * pos(peak);
    p.line_segment([pos2(x, r.min.y - 4.0), pos2(x, r.max.y + 4.0)], Stroke::new(2.0, l.text));
}

/// Hook after the panels: while a chapter is read the teleprompter covers the whole window.
pub fn overlay(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let hear = listening(app);
    if !live(app) && !hear {
        return;
    }
    let st = state(app);
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("hyprcut-record-overlay")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        if hear {
            listen_view(app, ui, rect, &st);
        } else {
            teleprompter(app, ui, rect, &st);
        }
    });
}

fn teleprompter(app: &mut FilmcraftApp, ui: &mut egui::Ui, s: Rect, st: &Value) {
    let l = look();
    let p = ui.painter().clone();
    p.rect_filled(s, 0.0, l.bg);
    let phase = st["phase"].as_str().unwrap_or("");
    let pad = 40.0;
    // ---- top line
    let ty = s.min.y + 32.0;
    crate::hyprcut_brand::paint_mark(&p, pos2(s.min.x + pad, ty - 14.0), 28.0);
    p.text(pos2(s.min.x + pad + 48.0, ty), Align2::LEFT_CENTER, "T O K I G A M I", Tokens::semibold(17.0), l.text);
    p.text(pos2(s.min.x + pad + 238.0, ty), Align2::LEFT_CENTER, "vo", mono(17.0), l.dim);
    let ch = st["chapter"].as_u64().unwrap_or(1) as usize;
    let ch_title = st["chapters"][ch - 1]["title"].as_str().unwrap_or("").to_lowercase();
    p.text(pos2(s.center().x, ty), Align2::CENTER_CENTER, format!("{} · {}", app.session.project.name, short(&ch_title, 50)), mono(17.0), l.dim);
    let round = st["round"].as_u64().unwrap_or(1);
    let elapsed = st["elapsed"].as_f64().unwrap_or(0.0);
    let (rec, dot) = match phase {
        "take" => (format!("REC · take {} · reading {round} of 2", st["take"]), true),
        "countIn" => ("starting".to_string(), false),
        _ => ("paused".to_string(), false),
    };
    let rf = Tokens::semibold(18.0);
    let tw = text_w(ui.ctx(), &rec, &rf);
    let time = format!("{}:{:02}", (elapsed / 60.0) as u64, (elapsed % 60.0) as u64);
    let rx = s.max.x - pad - 60.0 - tw;
    if dot {
        p.circle_filled(pos2(rx - 22.0, ty), 9.0, l.accent);
        p.circle_stroke(pos2(rx - 22.0, ty), 13.0, Stroke::new(4.0, l.accent.gamma_multiply(0.25)));
    } else {
        p.circle_stroke(pos2(rx - 22.0, ty), 8.0, Stroke::new(2.0, l.dim));
    }
    p.text(pos2(rx, ty), Align2::LEFT_CENTER, rec, rf, l.text);
    p.text(pos2(s.max.x - pad, ty), Align2::RIGHT_CENTER, time, mono(17.0), l.dim);

    // ---- the lines
    let big = (s.width() / 30.0).clamp(34.0, 66.0);
    let small = big * 0.47;
    let x0 = s.min.x + s.width() * 0.115;
    let wrap = s.width() * 0.77;
    let cur = st["current"].as_str().unwrap_or("").to_string();
    if phase == "countIn" {
        let n = st["countIn"].as_f64().unwrap_or(0.0).ceil().max(1.0);
        p.text(pos2(s.center().x, s.center().y - 120.0), Align2::CENTER_CENTER, format!("{n:.0}"), Tokens::semibold(big * 3.0), l.accent);
        let g = p.layout(cur, mono(small * 1.3), l.dim, wrap);
        let gw = g.size().x;
        p.galley(pos2(s.center().x - gw / 2.0, s.center().y + 20.0), g, l.dim);
        p.text(pos2(s.center().x, s.center().y + 200.0), Align2::CENTER_CENTER, "first line · read when the count ends", mono(15.0), l.faint);
    } else {
        let cue = &st["cue"];
        let (cue_text, cue_col) = match (phase, cue["cue"].as_str().unwrap_or("read")) {
            ("paused", _) => ("PAUSED · SPACE GOES ON".to_string(), l.dim),
            (_, "onceMore") => ("ONCE MORE".to_string(), l.blue),
            (_, "again") => (cue["why"].as_str().unwrap_or("again").to_uppercase(), l.warn),
            _ => ("READ".to_string(), l.accent),
        };
        let gc = p.layout(cur, Tokens::semibold(big), if phase == "paused" { l.soft } else { l.text }, wrap - 52.0);
        let gp = p.layout(st["prev"].as_str().unwrap_or("").to_string(), mono(small), l.faint, wrap);
        let gn = p.layout(st["next"].as_str().unwrap_or("").to_string(), mono(small), l.faint, wrap);
        let gap = big * 1.3;
        let total = gp.size().y + gap + gc.size().y + gap + gn.size().y;
        let mut y = s.center().y - total / 2.0 - 30.0;
        p.galley(pos2(x0, y), gp.clone(), l.faint);
        y += gp.size().y + gap;
        p.text(pos2(x0 + 52.0, y - 14.0), Align2::LEFT_BOTTOM, cue_text, Tokens::semibold(20.0), cue_col);
        p.rect_filled(Rect::from_min_size(pos2(x0, y + 8.0), vec2(6.0, gc.size().y - 16.0)), 0.0, cue_col);
        let gh = gc.size().y;
        p.galley(pos2(x0 + 52.0, y), gc, l.text);
        y += gh + gap;
        p.galley(pos2(x0, y), gn, l.faint);
    }

    // ---- the foot: meter, progress, keys
    let fy = s.max.y - 120.0;
    let level = st["level"].as_f64().unwrap_or(0.0) as f32;
    let peak = st["takePeak"].as_f64().unwrap_or(0.0) as f32;
    p.text(pos2(s.min.x + pad, fy), Align2::LEFT_CENTER, "mic", mono(14.0), l.dim);
    meter(&p, Rect::from_min_size(pos2(s.min.x + pad + 44.0, fy - 4.0), vec2(420.0, 8.0)), level, peak, &l);
    let db = 20.0 * level.max(1e-6).log10();
    p.text(pos2(s.min.x + pad + 484.0, fy), Align2::LEFT_CENTER, format!("{db:.0} dB"), mono(14.0), if level >= 0.999 { l.red } else { l.dim });
    let rec_s = st["recordedSeconds"].as_f64().unwrap_or(0.0);
    p.text(
        pos2(s.max.x - pad, fy),
        Align2::RIGHT_CENTER,
        format!("line {} of {} · {}:{:02} recorded", st["line"], st["lines"], (rec_s / 60.0) as u64, (rec_s % 60.0) as u64),
        mono(14.0),
        l.dim,
    );
    let lines = st["lines"].as_u64().unwrap_or(1).max(1) as usize;
    let line = st["line"].as_u64().unwrap_or(1) as usize;
    let done = st["linesDone"].as_u64().unwrap_or(0) as usize;
    let tw = (s.width() - 2.0 * pad) / lines as f32;
    let r = &app.session.hyprcut_record;
    for i in 0..lines {
        let c = if i + 1 == line {
            l.text
        } else if r.line_done(r.chapter, i) {
            l.dim
        } else {
            l.line
        };
        let x = s.min.x + pad + tw * i as f32;
        p.rect_filled(Rect::from_min_size(pos2(x, fy + 26.0), vec2((tw - 4.0).max(1.0), 10.0)), 0.0, c);
    }
    let _ = done;
    let keys: &[(&str, &str)] = &[("space", "pause"), ("R", "again"), ("←", "back a line"), ("→", "skip"), ("K", "keep this take")];
    let ky = fy + 70.0;
    let mut x = s.min.x + pad;
    for (k, w) in keys {
        x += kbd(&p, ui.ctx(), pos2(x, ky), k, w, &l) + 34.0;
    }
    let ew = text_w(ui.ctx(), "esc", &mono(14.0)) + 16.0 + 9.0 + text_w(ui.ctx(), "stop and save", &mono(16.0));
    kbd(&p, ui.ctx(), pos2(s.max.x - pad - ew, ky), "esc", "stop and save", &l);
    let err = st["error"].as_str().unwrap_or("");
    let msg = st["message"].as_str().unwrap_or("");
    if !err.is_empty() || !msg.is_empty() {
        p.text(
            pos2(s.center().x, fy - 40.0),
            Align2::CENTER_CENTER,
            if err.is_empty() { msg } else { err },
            mono(16.0),
            if err.is_empty() { l.dim } else { l.red },
        );
    }
}

/// The listening: the line heard in big text, the one before and after faint, the chapter's takes
/// as a bar with the position on it.
fn listen_view(app: &mut FilmcraftApp, ui: &mut egui::Ui, s: Rect, st: &Value) {
    let l = look();
    let p = ui.painter().clone();
    p.rect_filled(s, 0.0, l.bg);
    let ls = &st["listen"];
    let pad = 40.0;
    let ty = s.min.y + 32.0;
    crate::hyprcut_brand::paint_mark(&p, pos2(s.min.x + pad, ty - 14.0), 28.0);
    p.text(pos2(s.min.x + pad + 48.0, ty), Align2::LEFT_CENTER, "T O K I G A M I", Tokens::semibold(17.0), l.text);
    p.text(pos2(s.min.x + pad + 238.0, ty), Align2::LEFT_CENTER, "vo", mono(17.0), l.dim);
    let ch = st["chapter"].as_u64().unwrap_or(1) as usize;
    let ch_title = st["chapters"][ch.saturating_sub(1)]["title"].as_str().unwrap_or("").to_lowercase();
    p.text(pos2(s.center().x, ty), Align2::CENTER_CENTER, format!("{} · {}", app.session.project.name, short(&ch_title, 50)), mono(17.0), l.dim);
    let loading = ls["loading"].as_bool().unwrap_or(true);
    let head = if loading { "reading the takes…".to_string() } else { format!("LISTEN · line {} · take {}", ls["line"], ls["take"]) };
    let pos = ls["position"].as_f64().unwrap_or(0.0);
    let total = ls["total"].as_f64().unwrap_or(0.0);
    let clock = |t: f64| format!("{}:{:02}", (t / 60.0) as u64, (t % 60.0) as u64);
    let time = format!("{} / {}", clock(pos), clock(total));
    let rf = Tokens::semibold(18.0);
    let tw = text_w(ui.ctx(), &head, &rf);
    let rx = s.max.x - pad - text_w(ui.ctx(), &time, &mono(17.0)) - 40.0 - tw;
    // a play mark: a triangle in the blue of the second reading
    let c = pos2(rx - 22.0, ty);
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 7.0, c.y - 9.0), pos2(c.x + 9.0, c.y), pos2(c.x - 7.0, c.y + 9.0)], l.blue, Stroke::NONE));
    p.text(pos2(rx, ty), Align2::LEFT_CENTER, head, rf, l.text);
    p.text(pos2(s.max.x - pad, ty), Align2::RIGHT_CENTER, time, mono(17.0), l.dim);

    // ---- the lines
    let big = (s.width() / 30.0).clamp(34.0, 66.0);
    let small = big * 0.47;
    let x0 = s.min.x + s.width() * 0.115;
    let wrap = s.width() * 0.77;
    let gc = p.layout(ls["text"].as_str().unwrap_or("").to_string(), Tokens::semibold(big), l.text, wrap - 52.0);
    let gp = p.layout(ls["prev"].as_str().unwrap_or("").to_string(), mono(small), l.faint, wrap);
    let gn = p.layout(ls["next"].as_str().unwrap_or("").to_string(), mono(small), l.faint, wrap);
    let gap = big * 1.3;
    let total_h = gp.size().y + gap + gc.size().y + gap + gn.size().y;
    let mut y = s.center().y - total_h / 2.0 - 30.0;
    p.galley(pos2(x0, y), gp.clone(), l.faint);
    y += gp.size().y + gap;
    p.text(pos2(x0 + 52.0, y - 14.0), Align2::LEFT_BOTTOM, "LISTENING", Tokens::semibold(20.0), l.blue);
    // the bar beside the line fills as the take plays
    let gh = gc.size().y;
    let bar = Rect::from_min_size(pos2(x0, y + 8.0), vec2(6.0, (gh - 16.0).max(1.0)));
    p.rect_filled(bar, 0.0, l.line);
    let from = ls["lineFrom"].as_f64().unwrap_or(0.0);
    let len = ls["lineSeconds"].as_f64().unwrap_or(0.0).max(1e-3);
    let share = ((pos - from) / len).clamp(0.0, 1.0) as f32;
    p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width(), bar.height() * share)), 0.0, l.blue);
    p.galley(pos2(x0 + 52.0, y), gc, l.text);
    y += gh + gap;
    p.galley(pos2(x0, y), gn, l.faint);

    // ---- the foot: the chapter's takes, where it is, the keys
    let fy = s.max.y - 120.0;
    let count = ls["count"].as_u64().unwrap_or(0);
    p.text(pos2(s.min.x + pad, fy), Align2::LEFT_CENTER, format!("take {} of {count} · the last good take of each line", ls["at"]), mono(14.0), l.dim);
    let msg = st["message"].as_str().unwrap_or("");
    let err = st["error"].as_str().unwrap_or("");
    if !err.is_empty() || !msg.is_empty() {
        p.text(pos2(s.max.x - pad, fy), Align2::RIGHT_CENTER, if err.is_empty() { msg } else { err }, mono(14.0), if err.is_empty() { l.warn } else { l.red });
    }
    let track = Rect::from_min_size(pos2(s.min.x + pad, fy + 26.0), vec2(s.width() - 2.0 * pad, 10.0));
    p.rect_filled(track, 0.0, l.line);
    if total > 0.0 {
        let x = |t: f64| track.min.x + track.width() * (t / total).clamp(0.0, 1.0) as f32;
        p.rect_filled(Rect::from_min_max(track.min, pos2(x(pos), track.max.y)), 0.0, l.dim);
        p.rect_filled(Rect::from_min_max(pos2(x(from), track.min.y), pos2(x(from + len), track.max.y)), 0.0, l.blue);
        p.line_segment([pos2(x(pos), track.min.y - 5.0), pos2(x(pos), track.max.y + 5.0)], Stroke::new(2.0, l.text));
    }
    let keys: &[(&str, &str)] = &[("←", "line before"), ("→", "next line"), ("R", "read this line again")];
    let ky = fy + 70.0;
    let mut x = s.min.x + pad;
    for (k, w) in keys {
        x += kbd(&p, ui.ctx(), pos2(x, ky), k, w, &l) + 34.0;
    }
    let ew = text_w(ui.ctx(), "esc", &mono(14.0)) + 16.0 + 9.0 + text_w(ui.ctx(), "stop listening", &mono(16.0));
    kbd(&p, ui.ctx(), pos2(s.max.x - pad - ew, ky), "esc", "stop listening", &l);
}

/// A key cap and its word; answers the width drawn.
fn kbd(p: &egui::Painter, ctx: &egui::Context, at: Pos2, key: &str, word: &str, l: &Look) -> f32 {
    let kf = mono(14.0);
    let kw = text_w(ctx, key, &kf) + 16.0;
    let kr = Rect::from_min_size(pos2(at.x, at.y - 13.0), vec2(kw.max(28.0), 26.0));
    p.rect_filled(kr, 3.0, l.panel);
    p.rect_stroke(kr, 3.0, Stroke::new(1.0, l.line), StrokeKind::Inside);
    p.line_segment([pos2(kr.min.x + 2.0, kr.max.y), pos2(kr.max.x - 2.0, kr.max.y)], Stroke::new(2.0, l.line));
    p.text(kr.center(), Align2::CENTER_CENTER, key, kf, l.text);
    let wf = mono(16.0);
    p.text(pos2(kr.max.x + 9.0, at.y), Align2::LEFT_CENTER, word, wf.clone(), l.dim);
    kr.width() + 9.0 + text_w(ctx, word, &wf)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The intro's "how it works" link sits at the card's right edge and the title stops short of
    /// it, a long film name cut with "…": the link once drew over the title (it got the second
    /// column's x, 230 px in).
    #[test]
    fn hyprcut_record_intro_title_stops_before_the_link() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let p = ui.painter().clone();
            for card_w in [1180.0, 700.0] {
                let c = Rect::from_min_size(pos2(0.0, 0.0), vec2(card_w, 790.0));
                let (x0, right) = (c.min.x + 52.0, intro_right(c));
                assert!(right > x0 + 230.0 + 200.0, "the link is right of the second column at {card_w}");
                let room = title_room(&p, right - x0);
                assert!(room < right - x0 - 60.0, "room is left for the link at {card_w}");
                let long = title_galley(&p, "the shaker cabinet door with the hand cut dovetails · vo".into(), room, Color32::WHITE);
                assert!(long.size().x <= room + 1.0, "{} wider than {room}", long.size().x);
                let short = title_galley(&p, "door · vo".into(), room, Color32::WHITE);
                assert!(short.size().x < long.size().x, "a short title is drawn whole");
            }
        })
        .textures_delta
        .clear();
    }
}
