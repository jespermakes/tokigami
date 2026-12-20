//! Tokigami: the making of a film on the Start page (Jesper Makes fork, 17 Dec 2026, layout C).
//!
//! Under the drop box: four steps in making order (record, vo cut, rough cut, the editor) and, under
//! all of them, the agent, which is not a step but works beside you on each one. Each tile says
//! what it does, how it stands on this machine and offers one action; keys 1 to 5, Tab and the
//! arrows move between them, Enter does it.
//!
//! VO cut and rough cut run through your own agent: their action, "show how", opens a card in place
//! under the tiles (`wf::how`): the folders Tokigami made for the film, the one line that lets the
//! agent reach this window, where to start it, and the prompts to paste, each with a copy button. Every action is `hyprcut.workflow {"step":...}`, so the
//! agent can do what a click does.
//!
//! What is installed is looked up on workers (PATH reads and program starts touch the drive:
//! HYPRCUT.md rule 7); the tiles say "checking" until they answer. The agents are looked for again
//! every [`RECHECK`] while Start is shown, so an agent installed meanwhile turns its tile ready.
//! VO cut and rough cut are asked through their own `about --json` (`hyprcut_addons.rs`) only when
//! Start opens, when an install ends and on `hyprcut.addons.check`; their tiles say what that
//! answer says: ready, not installed, missing a part (named), needs update, not working, installing.
//! Install is the plain script in a terminal the user sees; the agent comes in
//! only after an install failed. Record's tile and tab go by `record.state`'s `hasScript`/`hasTakes`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::hyprcut::Tokens;
use egui::{Align2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_engine::hyprcut_workflow::{self as wf, Found, State, Step};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::state::Mode;

// the add-ons' handshake, install and update; declared here so `lib.rs` stays untouched
#[path = "hyprcut_addons.rs"]
pub mod addons;
use filmcraft_engine::hyprcut_addons as addon_ids;

// how a step's tile looks: its pixel icon, the parts and where they go
#[path = "hyprcut_step_look.rs"]
mod look;

/// How often Start looks again for the agents (a PATH read; the add-ons are not asked in a loop).
const RECHECK: Duration = Duration::from_secs(20);

/// The agents last found, and when.
static AGENTS: Mutex<Option<(Found, Instant)>> = Mutex::new(None);
static LOOKING: AtomicBool = AtomicBool::new(false);
/// The frame Start was last drawn in.
static DRAWN: Mutex<Option<u64>> = Mutex::new(None);
/// The step whose "show how" card is open.
static HOW_OPEN: Mutex<Option<Step>> = Mutex::new(None);
/// The folders last asked to be made, and how that went (None while the worker runs).
static MADE: Mutex<Option<(Vec<PathBuf>, Option<Result<(), String>>)>> = Mutex::new(None);
/// The card's height as last drawn, so the page leaves room for it.
static CARD_H: Mutex<f32> = Mutex::new(0.0);

/// What is known, asking the workers again when it is stale. Never reads the drive itself.
/// None until the agents were looked for once.
fn found(app: &mut FilmcraftApp, ctx: &egui::Context) -> Option<Found> {
    let known = AGENTS.lock().ok().and_then(|f| f.clone());
    let stale = known.as_ref().is_none_or(|(_, at)| at.elapsed() >= RECHECK);
    if stale && !LOOKING.swap(true, Ordering::AcqRel) {
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("hyprcut-workflow".into()).spawn(move || {
            let mut f = Found::default();
            wf::probe_agents(&mut f);
            if let Ok(mut slot) = AGENTS.lock() {
                *slot = Some((f, Instant::now()));
            }
            LOOKING.store(false, Ordering::Release);
            ctx.request_repaint();
        });
        if spawned.is_err() {
            LOOKING.store(false, Ordering::Release);
        }
    }
    let (mut f, _) = known?;
    addons::fill(&mut f);
    if app.project_open() && app.session.path.is_some() {
        (f.has_script, f.has_takes) = filmcraft_engine::hyprcut_record::uses(&mut app.session);
    }
    Some(f)
}

/// Start is drawn: when it was not drawn in the frame before (or never), it opened, so the add-ons
/// are asked again. Counted in frames, not seconds: an idle window draws no frames, so a pause
/// with Start on screen is no reopening (SP-10: it was any two seconds without a frame).
fn opened(ctx: &egui::Context) {
    let Ok(mut drawn) = DRAWN.lock() else { return };
    let frame = ctx.cumulative_frame_nr();
    if reopened(*drawn, frame) {
        addons::recheck(ctx, false);
    }
    *drawn = Some(frame);
}

/// Whether Start drawn in `frame`, last drawn in `last`, was opened again in between.
fn reopened(last: Option<u64>, frame: u64) -> bool {
    last.is_none_or(|last| frame > last.saturating_add(1))
}

fn state(app: &FilmcraftApp, found: Option<&Found>, step: Step) -> State {
    found.map_or(State::Checking, |f| f.state(step, app.project_open()))
}

fn tile_id(step: Step) -> egui::Id {
    egui::Id::unique(("hc-workflow-tile", step.key()))
}

/// Whether keyboard focus is on one of the tiles (then the page's single keys still work).
pub fn owns_focus(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused()).is_some_and(|f| Step::ALL.into_iter().any(|s| tile_id(s) == f))
}

/// Hook, `menus::invoke_command`: `hyprcut.workflow` lists the steps, or does one step's action.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if let Some(r) = addons::command(ctx, id, params) {
        return Some(r);
    }
    if id != wf::WORKFLOW || !crate::hyprcut::enabled() {
        return None;
    }
    let known = found(app, ctx);
    let Some(key) = params.get("step").and_then(Value::as_str) else {
        if params.get("step").is_some_and(|s| !s.is_null()) {
            return Some(Err(tl!("step must be a word: record, vocut, roughcut, edit or agent").to_string()));
        }
        let mut report = wf::report(known.as_ref(), app.project_open());
        // what each add-on said about itself, for an agent that wants the versions and jobs
        if let Some(obj) = report.as_object_mut() {
            obj.insert("addons".into(), addons::known());
        }
        return Some(Ok(report));
    };
    let Some(step) = Step::parse(key) else {
        return Some(Err(tlf!("No step called {key}: record, vocut, roughcut, edit or agent.", key = key)));
    };
    Some(act(app, ctx, step, known.as_ref()))
}

/// Does what the tile of `step` offers, in the state it is in.
fn act(app: &mut FilmcraftApp, ctx: &egui::Context, step: Step, found: Option<&Found>) -> Result<Value, String> {
    let st = state(app, found, step);
    let done = |says: String| json!({"step": step.key(), "state": st.key(), "says": says});
    match (step, st) {
        (_, State::Checking) => Err(tl!("Still looking for what is installed. Try again in a moment.").to_string()),
        (_, State::NeedsFilm) => {
            // as the drop box's "new film"; the tile opens once the film is there
            crate::menus::invoke(app, ctx, "file.newProject", json!({}))?;
            Ok(done(tl!("A new film is started. Press the tile again to go on.").to_string()))
        }
        (Step::Record, _) => {
            crate::hyprcut_record::set_open(app, true);
            Ok(done(String::new()))
        }
        (Step::Edit, _) => {
            crate::hyprcut_color::mode_pressed(app, ctx, Mode::Edit);
            app.set_mode(Mode::Edit);
            Ok(done(String::new()))
        }
        (Step::VoCut | Step::RoughCut, State::Ready | State::WithAgent) => {
            // TODO(vocut-page): the VO cut and rough cut pages (15 Dec design §4) start jobs from about's `jobs`
            let Some(how) = wf::how(step, &places(app, found)) else { return Err(tl!("No card for this step.").to_string()) };
            let open = HOW_OPEN.lock().map(|mut o| {
                let open = *o != Some(step);
                *o = open.then_some(step);
                open
            });
            let mut answer = done(if open.unwrap_or(false) {
                tlf!("How your agent runs {name} is open under the tiles.", name = crate::i18n::t(step.name()))
            } else {
                tl!("Closed.").to_string()
            });
            answer["how"] = how.to_json();
            Ok(answer)
        }
        (Step::Agent, State::Ready) => {
            open_agent(app);
            let names = found.map(|f| f.agents.join(", ")).unwrap_or_default();
            Ok(done(tlf!("The agent panel is open ({names}). Say what the film needs.", names = names)))
        }
        (Step::Agent, _) => {
            // the agent panel lists the agents it knows and how to get one (agent-choice); it lives in a film
            if app.project_open() {
                open_agent(app);
            }
            let says = tl!("No coding agent found. Install Claude Code or Codex, then pick it in the agent panel.").to_string();
            app.status(says.clone());
            Err(says)
        }
        (Step::RoughCut, State::NeedsClaude) => {
            // Claude Code's own install, in a terminal that waits for Enter (the agent panel's way)
            let r = crate::menus::invoke(app, ctx, filmcraft_engine::hyprcut_agents::INSTALL, json!({"agent": "claude"}))?;
            let says = tl!("Rough cut's picture choices are made by Claude Code. A terminal installs it; log in there, then come back.").to_string();
            app.status(says.clone());
            Ok(json!({"step": step.key(), "state": st.key(), "says": says, "agent": r}))
        }
        (Step::VoCut | Step::RoughCut, _) => {
            let tool = step.program().unwrap_or_default();
            let id = match st {
                State::Installing | State::NeedsNewerEditor => {
                    addons::stop_waiting(ctx, tool);
                    let says = tlf!("Checking {name} again.", name = step.name());
                    app.status(says.clone());
                    return Ok(done(says));
                }
                State::InstallFailed => addon_ids::FIX,
                State::NeedsUpdate => addon_ids::UPDATE,
                _ => addon_ids::INSTALL,
            };
            let r = crate::menus::invoke(app, ctx, id, json!({"tool": tool}))?;
            let says = r.get("says").and_then(Value::as_str).unwrap_or_default().to_string();
            app.status(says.clone());
            Ok(json!({"step": step.key(), "state": st.key(), "says": says, "terminal": r.get("terminal"), "command": r.get("command")}))
        }
    }
}

/// Where the card points, from what the window knows: never reads a drive (the editor's own path
/// and the CLI's name, as Settings says it, are looked up once on the machine's own disk).
fn places(app: &FilmcraftApp, found: Option<&Found>) -> wf::Places {
    static CLI: OnceLock<Option<PathBuf>> = OnceLock::new();
    let cli = CLI
        .get_or_init(|| {
            let named = crate::hyprcut_names::cli();
            // the package's tokigami-cli on the PATH: the card says it bare, as Settings does
            if named == "tokigami-cli" {
                return None;
            }
            let name = std::path::Path::new(named).file_name()?.to_owned();
            std::env::current_exe().ok().and_then(|e| wf::cli_beside(&e)).map(|p| p.with_file_name(name))
        })
        .clone();
    wf::Places {
        film: app.session.path.as_deref().and_then(filmcraft_engine::hyprcut_record::film_box),
        tools: addon_ids::addons_dir(),
        cli,
        // Claude Code when it is there (or nothing is), else the first agent found, any of the five
        agent: found.filter(|f| !f.claude).and_then(|f| f.agents.iter().find_map(|a| wf::agent_key(a))).unwrap_or("claude"),
        vocut_repo: addon_ids::VOCUT.repo_now(),
        roughcut_repo: addon_ids::ROUGHCUT.repo_now(),
    }
}

/// The room the open card takes on the page (0 when none is open).
pub fn card_room() -> f32 {
    let open = HOW_OPEN.lock().is_ok_and(|o| o.is_some());
    if open { CARD_H.lock().map_or(0.0, |h| *h + 12.0) } else { 0.0 }
}

/// Makes the card's folders on a worker, once per set of folders.
fn make_folders(how: &wf::How, ctx: &egui::Context, film: Option<&str>) {
    let dirs: Vec<PathBuf> = how.folders.iter().map(|(_, d)| d.clone()).collect();
    if !film.is_some_and(filmcraft_engine::hyprcut_box::known_box) {
        return; // film folder: never box folders in a shared folder, nor before a worker knows
    }
    let Ok(mut made) = MADE.lock() else { return };
    if dirs.is_empty() || made.as_ref().is_some_and(|(d, _)| *d == dirs) {
        return;
    }
    *made = Some((dirs, None));
    let (how, ctx) = (how.clone(), ctx.clone());
    let _ = std::thread::Builder::new().name("hyprcut-how-folders".into()).spawn(move || {
        let r = wf::make_folders(&how).map_err(|e| e.to_string());
        if let Ok(mut made) = MADE.lock()
            && let Some((_, slot)) = made.as_mut()
        {
            *slot = Some(r);
        }
        ctx.request_repaint();
    });
}

/// The "show how" card of `step` from `top`, across `[left, right]`; returns where it ends.
fn card(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, [left, right]: [f32; 2], top: f32, step: Step, typing: bool) -> f32 {
    let pal = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    let known = found(app, &ctx);
    let Some(how) = wf::how(step, &places(app, known.as_ref())) else { return top };
    make_folders(&how, &ctx, app.session.path.as_deref());
    let made = MADE.lock().ok().and_then(|m| m.as_ref().and_then(|(_, r)| r.clone()));
    let h_est = CARD_H.lock().map_or(300.0, |h| if *h > 0.0 { *h } else { 300.0 });
    let r = Rect::from_min_size(pos2(left, top), vec2(right - left, h_est));
    p.rect_filled(r, 0.0, pal.tile);
    p.rect_stroke(r, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
    let clip = p.with_clip_rect(r);
    let x0 = left + 18.0;
    let x_copy = right - 18.0 - 54.0;
    let mut y = top + 14.0;
    let title = tlf!("{name}, with your agent", name = crate::i18n::t(step.name()));
    clip.text(pos2(x0, y), Align2::LEFT_TOP, &title, Tokens::ui(14.0), pal.text);
    clip.text(pos2(right - 18.0, y), Align2::RIGHT_TOP, tl!("esc closes"), Tokens::ui(11.5), pal.dim);
    y += 26.0;
    let mut n = 0;
    let mut copy_row = |app: &mut FilmcraftApp, y: f32, what: &str, shown: &str, text: &str, mono: bool| {
        n += 1;
        let label_w = if what.is_empty() { 0.0 } else { 140.0 };
        if !what.is_empty() {
            clip.text(pos2(x0 + 22.0, y), Align2::LEFT_CENTER, what, Tokens::ui(12.0), pal.soft);
        }
        let font = if mono { Tokens::mono(12.0) } else { Tokens::ui(12.0) };
        let room = x_copy - 12.0 - (x0 + 22.0 + label_w);
        // a path too long for the row loses its start, so the folder's own name stays in sight
        let char_w = ui.ctx().fonts_mut(|f| f.layout_no_wrap("0".into(), font.clone(), pal.text).size().x).max(1.0);
        let fits = (room / char_w) as usize;
        let count = shown.chars().count();
        let line = if !mono || count <= fits || fits < 8 {
            shown.to_string()
        } else if what.is_empty() || what.starts_with(' ') {
            // a command keeps its start and its end: what it runs, and on what
            let head: String = shown.chars().take(fits / 2).collect();
            let tail: String = shown.chars().skip(count + 1 + fits / 2 - fits).collect();
            format!("{head}…{tail}")
        } else {
            format!("…{}", shown.chars().skip(count + 1 - fits).collect::<String>())
        };
        p.with_clip_rect(Rect::from_min_max(pos2(x0, y - 10.0), pos2(x_copy - 12.0, y + 10.0))).text(
            pos2(x0 + 22.0 + label_w, y),
            Align2::LEFT_CENTER,
            line,
            font,
            pal.text,
        );
        let br = Rect::from_center_size(pos2(x_copy + 27.0, y), vec2(54.0, 20.0));
        let resp = ui.interact(br, egui::Id::unique(("hc-how-copy", step.key(), n)), Sense::click());
        let name = if what.is_empty() { format!("copy {shown}") } else { format!("copy {what}: {shown}") };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        app.auto.add_response(&format!("home.workflow.how.copy.{n}"), &resp, &name);
        let hot = resp.hovered() || resp.has_focus();
        p.rect_stroke(br, 0.0, Stroke::new(1.0, if hot { pal.accent } else { pal.raise }), StrokeKind::Inside);
        p.text(br.center(), Align2::CENTER_CENTER, tl!("copy"), Tokens::ui(11.5), if hot { pal.text } else { pal.soft });
        if resp.has_focus() {
            p.rect_stroke(br.expand(2.0), 0.0, Stroke::new(1.0, pal.text), StrokeKind::Outside);
        }
        if resp.clicked() {
            ui.ctx().copy_text(text.to_string());
            app.status(tl!("Copied.").to_string());
        }
    };
    let head = |y: f32, num: u32, words: &str| {
        let kr = Rect::from_center_size(pos2(x0 + 8.0, y), vec2(16.0, 16.0));
        clip.rect_stroke(kr, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
        clip.text(kr.center(), Align2::CENTER_CENTER, num.to_string(), Tokens::ui(10.5), pal.accent);
        clip.text(pos2(x0 + 22.0, y), Align2::LEFT_CENTER, words, Tokens::ui(12.5), pal.text);
    };
    let mut num = 0;
    // 1: the folders
    num += 1;
    let folders_say = match (&made, how.needs_film) {
        (_, true) => tl!("Save your film first: Tokigami makes its folders beside it.").to_string(),
        (Some(Ok(())), _) => tl!("Tokigami made these folders for this film").to_string(),
        (Some(Err(e)), _) => tlf!("Tokigami could not make these folders: {e}", e = e),
        (None, _) => tl!("Making the folders for this film…").to_string(),
    };
    head(y, num, &folders_say);
    y += 20.0;
    for (what, dir) in &how.folders {
        let path = dir.to_string_lossy();
        copy_row(app, y, crate::i18n::t(what), &path, &path, true);
        y += 20.0;
    }
    y += 4.0;
    // 2: once, let the agent reach the window
    num += 1;
    head(y, num, tl!("Once: Settings › AI Integrations › Let AI agents use this window, and in a terminal:"));
    y += 20.0;
    copy_row(app, y, "", &how.connect, &how.connect, true);
    y += 24.0;
    // 3: open the agent
    num += 1;
    head(y, num, "");
    copy_row(app, y, &format!(" {}", tl!("start your agent")), &how.open, &how.open, true);
    y += 24.0;
    // 4: paste
    num += 1;
    head(y, num, tl!("Paste these, one at a time, and answer what it asks:"));
    y += 20.0;
    for (name, text) in &how.prompts {
        let shown = format!("“{text}”");
        copy_row(app, y, crate::i18n::t(name), &shown, text, false);
        y += 20.0;
    }
    y += 4.0;
    // 5: where it lands
    num += 1;
    head(y, num, crate::i18n::t(how.lands));
    y += 20.0;
    if let Some(video) = wf::VIDEO {
        clip.text(pos2(x0 + 22.0, y), Align2::LEFT_CENTER, video, Tokens::ui(12.0), pal.soft);
        y += 20.0;
    }
    let h = y + 10.0 - top;
    if let Ok(mut c) = CARD_H.lock() {
        if (*c - h).abs() > 0.5 {
            ctx.request_repaint();
        }
        *c = h;
    }
    app.auto.add(&format!("home.workflow.how.{}", step.key()), r, &title);
    if !typing
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        && let Ok(mut o) = HOW_OPEN.lock()
    {
        *o = None;
    }
    top + h
}

/// Opens the agent panel in the editor, as Ctrl+J does when it is closed.
fn open_agent(app: &mut FilmcraftApp) {
    use crate::dock::{LayoutExt, PanelKind};
    crate::hyprcut_record::set_open(app, false);
    app.set_mode(Mode::Edit);
    if app.ui.dock.is_visible(PanelKind::Agent) {
        return;
    }
    if !app.ui.dock.contains(&PanelKind::Agent) {
        let near =
            [PanelKind::Effects, PanelKind::LumetriColor, PanelKind::Properties].into_iter().find(|k| app.ui.dock.contains(k)).unwrap_or(PanelKind::Source);
        app.ui.dock.open_near(PanelKind::Agent, near);
    }
    app.show_panel(PanelKind::Agent);
}

fn words(step: Step) -> (&'static str, &'static str) {
    (crate::i18n::t(step.name()), crate::i18n::t(step.line()))
}

/// Draws the steps from `top` across `left..right` and returns where they end.
/// `typing`: a text field has the keyboard, so 1 to 5 are not ours.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, left: f32, right: f32, top: f32, typing: bool) -> f32 {
    let pal = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    opened(&ctx);
    if let Some(notice) = addons::take_notice() {
        app.status(notice);
    }
    let known = found(app, &ctx);
    // the section title is Start's fold row above (hyprcut_start::fold_row)
    let width = right - left;
    let gap = 12.0;
    let four = [Step::Record, Step::VoCut, Step::RoughCut, Step::Edit];
    let card_w = (width - gap * 3.0) / 4.0;
    // as tall as the longest line needs: name, the line, the state row
    let text_h = four
        .iter()
        .flat_map(|s| [words(*s).1.to_string(), known.as_ref().map(|f| f.detail(*s, app.project_open())).unwrap_or_default()])
        .map(|t| ctx.fonts_mut(|f| f.layout(t, look::promise_font(), pal.soft, card_w - 32.0).size().y))
        .fold(0.0, f32::max);
    let card_h = look::card_height(text_h);
    let y = top;
    let mut rects: Vec<(Step, Rect)> =
        four.iter().enumerate().map(|(i, s)| (*s, Rect::from_min_size(pos2(left + i as f32 * (card_w + gap), y), vec2(card_w, card_h)))).collect();
    // the open "show how" card sits under the four, the agent's bar under it
    let open_card = HOW_OPEN.lock().ok().and_then(|o| *o).filter(|s| matches!(s, Step::VoCut | Step::RoughCut));
    let card_end = match open_card {
        Some(step) => card(app, ui, p, [left, right], y + card_h + 12.0, step, typing),
        None => y + card_h,
    };
    let agent = Rect::from_min_size(pos2(left, card_end + 10.0), vec2(width, look::AGENT_H));
    rects.push((Step::Agent, agent));

    let mut asked = None;
    for (i, (step, r)) in rects.iter().copied().enumerate() {
        let st = state(app, known.as_ref(), step);
        let (name, plain) = words(step);
        // what a state names (the missing part, the error, which side to update) takes the line's place
        let detail = known.as_ref().map(|f| f.detail(step, app.project_open())).unwrap_or_default();
        let line: &str = if detail.is_empty() { plain } else { &detail };
        let action = crate::i18n::t(wf::action(step, st));
        let key = char::from(b'1' + i as u8).to_string();
        let resp = ui.interact(r, tile_id(step), Sense::click());
        let label = if detail.is_empty() {
            format!("{name}, {}: {action} ({key})", crate::i18n::t(st.key()))
        } else {
            format!("{name}, {}, {detail}: {action} ({key})", crate::i18n::t(st.key()))
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, st != State::Checking, &label));
        app.auto.add_response(&format!("home.workflow.{}", step.key()), &resp, &label);
        let state_word = state_word(step, st);
        let tile = look::Tile {
            step,
            key: &key,
            name,
            line,
            state: st,
            state_word: &state_word,
            action,
            hot: resp.hovered() || resp.has_focus(),
            focused: resp.has_focus(),
        };
        look::paint(app, ui, p, r, &tile); // the icon, the promise, learn more (SITE-1), the state, the action
        // keys: the number from anywhere on the page, Enter or a click on the tile, arrows between tiles
        let pressed = !typing && ctx.input_mut(|inp| inp.consume_key(egui::Modifiers::NONE, number_key(i)));
        if resp.clicked() || pressed {
            asked = Some(step);
        }
        if resp.has_focus() {
            let (prev, next) = ctx
                .input_mut(|inp| (inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft), inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)));
            let to = if next {
                Some((i + 1) % rects.len())
            } else if prev {
                Some((i + rects.len() - 1) % rects.len())
            } else {
                None
            };
            if let Some(to) = to {
                ctx.memory_mut(|m| m.request_focus(tile_id(rects[to].0)));
            }
        }
    }
    if let Some(step) = asked
        && let Err(e) = crate::menus::invoke(app, &ctx, wf::WORKFLOW, json!({"step": step.key()}))
    {
        app.status(e);
    }
    agent.max.y
}

/// The state as the tile says it: "ready, on studio" for an add-on that runs on another machine.
fn state_word(step: Step, st: State) -> String {
    let word = crate::i18n::t(st.key());
    match (st, step.program().and_then(addons::host_of)) {
        (State::Ready, Some(host)) => tlf!("ready, on {host}", host = host),
        _ => word.to_string(),
    }
}

fn number_key(i: usize) -> egui::Key {
    [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5][i.min(4)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_start_reopens_only_after_frames_without_it() {
        assert!(reopened(None, 5), "the first draw is an opening");
        assert!(!reopened(Some(5), 5), "a second pass of one frame is not");
        assert!(!reopened(Some(5), 6), "the next frame is not, however long the window sat idle");
        assert!(reopened(Some(5), 9), "frames drawn without Start between are");
    }
}
