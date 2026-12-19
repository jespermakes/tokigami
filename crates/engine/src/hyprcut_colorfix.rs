//! Hyprcut: Fix the Colours (Jesper Makes fork, 15 Dec 2026, `docs/hyprcut/fix-colors-2026-12-15.md`).
//!
//! Grading clip by clip is the job he hates. This does it for the whole film in two layers:
//!
//! 1. **The fix, per clip.** Each footage clip is measured on one frame from its middle, with every
//!    Color Grading on it switched off, by auto balance (`filmcraft_render::hyprcut_balance`):
//!    Temperature and Tint take the colour cast off (a warm one by half), Exposure lifts a dark shot
//!    (one stop at most, never darker). A shot with nothing white in it, or where the bright part is
//!    grass, keeps its colour. So a candle shot at night stays a night shot.
//! 2. **The look, the same on every clip**, from [`LOOKS`], at a strength from 0 to 100 %. It sits
//!    on top of the fix, so a dark shed shot and a sunny field shot end up looking like one film.
//!
//! Both go into one ordinary Color Grading effect per clip, so any clip can still be opened on the
//! colour page and changed by hand. The effect carries the parameter [`MARK`] (the look's id); a
//! clip whose grade has no mark was graded by hand and is left alone unless `all` is passed. Run it
//! again with another look and the marked grades are replaced. One undo step.
//!
//! Measuring reads the media: the UI runs [`measure`] on worker threads and passes the result as
//! `measured`, so the window never waits on a drive. Without `measured` the command measures itself
//! (CLI, agents). One hook: `commands.rs` adds [`commands`] to the list.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use filmcraft_project::{ClipId, EffectInstance, ItemId, MediaRef, Param, ParamValue, Project, Sequence};
use filmcraft_render::SourceProvider;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, has_seq};
use crate::hyprcut_bins::{Role, role};
use crate::{Result, Session};

const EFFECT: &str = "lumetri";
/// The parameter that marks a grade as made by Fix the Colours. Its value is the look's id.
pub const MARK: &str = "hyprcut_fix_colors";
/// The width the measuring frame is rendered at (auto balance shrinks it to 96 px anyway).
const MEASURE_WIDTH: f32 = 192.0;
/// Worker threads for [`measure`]: each one seeks into a different file.
const THREADS: usize = 4;

/// One value of a look: a number or a colour (tints), both scaled by the strength.
#[derive(Clone, Copy, Debug)]
pub enum Set {
    /// A Color Grading number. Temperature, Tint and Exposure are added to the clip's fix; the rest
    /// replace the default.
    Num(f64),
    /// A tint colour (shadows or highlights), mixed in from neutral grey.
    Tint([f32; 3]),
}

/// A look: our own names and values (AGENTS.md 22).
#[derive(Debug)]
pub struct Look {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub set: &'static [(&'static str, Set)],
}

/// The person's own turn of four dials on top of the look, each from -100 to 100, 0 for none. They
/// are not scaled by the strength: the strength is how much of the look, these are what he asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Adjust {
    /// Warmer (+) or cooler (-): up to 20 on Temperature.
    pub warmth: f32,
    /// Brighter or darker: up to one stop of Exposure.
    pub brightness: f32,
    /// Up to 50 on Contrast.
    pub contrast: f32,
    /// More or less colour: up to 60 on Saturation.
    pub colour: f32,
}

impl Adjust {
    pub const NONE: Adjust = Adjust { warmth: 0.0, brightness: 0.0, contrast: 0.0, colour: 0.0 };

    /// Reads `{"warmth":..,"brightness":..,"contrast":..,"colour":..}`; a missing dial is 0.
    pub fn from_json(v: Option<&Value>) -> Result<Adjust> {
        let Some(v) = v else { return Ok(Adjust::NONE) };
        let dial = |k: &str| -> Result<f32> {
            match v.get(k) {
                None | Some(Value::Null) => Ok(0.0),
                Some(x) => x
                    .as_f64()
                    .filter(|x| x.is_finite())
                    .map(|x| x.clamp(-100.0, 100.0) as f32)
                    .ok_or_else(|| bad("hyprcut.fixColors", format!("`adjust.{k}` must be a number from -100 to 100"))),
            }
        };
        Ok(Adjust { warmth: dial("warmth")?, brightness: dial("brightness")?, contrast: dial("contrast")?, colour: dial("colour")? })
    }
}

/// The looks, in the order the strip shows them.
pub const LOOKS: &[Look] = &[
    Look { id: "fixed", name: "Fixed only", about: "Each clip fixed, nothing on top: the yellow out, dark shots lifted.", set: &[] },
    Look {
        id: "bright",
        name: "Bright and clear",
        about: "More contrast and colour, crisp whites.",
        set: &[
            ("contrast", Set::Num(22.0)),
            ("whites", Set::Num(10.0)),
            ("blacks", Set::Num(-8.0)),
            ("vibrance", Set::Num(28.0)),
            ("saturation", Set::Num(112.0)),
        ],
    },
    Look {
        id: "warm",
        name: "Warm workshop",
        about: "Warm light, soft cool shadows. Wood looks like wood.",
        set: &[
            ("temperature", Set::Num(12.0)),
            ("contrast", Set::Num(10.0)),
            ("vibrance", Set::Num(10.0)),
            ("highlight_tint", Set::Tint([0.6, 0.53, 0.44])),
            ("shadow_tint", Set::Tint([0.47, 0.5, 0.54])),
        ],
    },
    Look {
        id: "faded",
        name: "Faded film",
        about: "Lifted blacks, softer contrast, muted colour. The old film look.",
        set: &[
            ("faded_film", Set::Num(40.0)),
            ("contrast", Set::Num(-12.0)),
            ("creative_sat", Set::Num(78.0)),
            ("highlight_tint", Set::Tint([0.56, 0.52, 0.46])),
        ],
    },
    Look {
        id: "cool",
        name: "Cool and quiet",
        about: "A little cool and less colour. Winter, fog, evening.",
        set: &[("temperature", Set::Num(-14.0)), ("contrast", Set::Num(12.0)), ("creative_sat", Set::Num(84.0)), ("shadow_tint", Set::Tint([0.45, 0.5, 0.56]))],
    },
    Look { id: "mono", name: "Black and white", about: "Black and white with some bite.", set: &[("saturation", Set::Num(0.0)), ("contrast", Set::Num(25.0))] },
];

pub fn look(id: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.id == id)
}

fn spec(id: &'static str, label: &'static str, params: &'static str, journal: bool, run: fn(&mut Session, &Value) -> Result<Value>) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec(
            "hyprcut.fixColors",
            "Fix the Colours",
            r#"{"look":str?,"strength":f64?,"adjust":{"warmth":f64?,"brightness":f64?,"contrast":f64?,"colour":f64?}?,"balance":bool?,"lift":bool?,"all":bool?,"clips":[id]?,"measured":[{"clip":id,"temperature":f64,"tint":f64,"exposure":f64}]?}  (left out: the film's own choices, see hyprcut.fixColors.choices)"#,
            true,
            fix_colors,
        ),
        CommandSpec { enabled: |_| Ok(()), ..spec("hyprcut.fixColors.looks", "Fix the Colours: looks", "{}", false, looks) },
        CommandSpec {
            enabled: |_| Ok(()),
            ..spec(
                "hyprcut.fixColors.saveLook",
                "Fix the Colours: save my own look",
                r#"{"name":str,"base":str?,"strength":f64?,"adjust":{"warmth":f64?,"brightness":f64?,"contrast":f64?,"colour":f64?}?}"#,
                false,
                save_look,
            )
        },
        CommandSpec {
            enabled: |_| Ok(()),
            ..spec("hyprcut.fixColors.deleteLook", "Fix the Colours: delete my own look", r#"{"name":str}"#, false, delete_look)
        },
        spec(
            "hyprcut.fixColors.choices",
            "Fix the Colours: choices",
            r#"{"look":str?,"strength":f64?,"adjust":{..}?,"balance":bool?,"lift":bool?,"all":bool?}  (the film's choices; the ones given are changed and kept)"#,
            false,
            choices_cmd,
        ),
        CommandSpec {
            menu: &["Clip"],
            enabled: has_seq,
            ..spec(OPEN, "Fix the Colours…", "{}  (the card with the looks and choices, in the open window)", false, window_only)
        },
        spec(
            RUN,
            "Fix the Colours: run with the card",
            "{choices as hyprcut.fixColors}  (in the open window, with the card showing the work)",
            false,
            window_only,
        ),
    ]
}

/// The ids the open window answers (the card): open it, or run it with the card showing.
pub const OPEN: &str = "hyprcut.fixColors.open";
pub const RUN: &str = "hyprcut.fixColors.run";

fn window_only(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(OPEN, "the card belongs to the open window; headless, run hyprcut.fixColors"))
}

/// What Fix the colours does, asked before it runs, kept per film (`hyprcut_fix_choices`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    /// A built-in look's id, or `mine:NAME`.
    pub look: String,
    /// 0 to 100.
    pub strength: f32,
    pub adjust: Adjust,
    /// Take each shot's colour cast off (white balance).
    pub balance: bool,
    /// Lift a dark shot, one stop at most.
    pub lift: bool,
    /// Also the clips he graded by hand.
    pub all: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Choices { look: "fixed".into(), strength: 100.0, adjust: Adjust::NONE, balance: true, lift: true, all: false }
    }
}

/// The on/off choices in the card's order: the key and the sentence.
pub const SWITCHES: [(&str, &str); 3] = [
    ("balance", "Take the colour cast off each shot (the yellow of indoor light)"),
    ("lift", "Lift dark shots, one stop at most; a night shot stays a night shot"),
    ("all", "Also the clips I graded by hand"),
];

const TOOL: &str = "colors";

/// The open film's choices: the ones it last ran with, or the defaults; and whether remembered.
pub fn choices_for(s: &Session) -> (Choices, bool) {
    match crate::hyprcut_fix_choices::get(s, TOOL).and_then(|v| serde_json::from_value(v).ok()) {
        Some(c) => (c, true),
        None => (Choices::default(), false),
    }
}

impl Choices {
    /// These choices with the ones `p` names on top.
    pub fn with(mut self, cmd: &str, p: &Value) -> Result<Choices> {
        if let Some(l) = p.get("look").and_then(Value::as_str) {
            self.look = l.to_string();
        }
        if let Some(v) = p.get("strength") {
            let v = v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`strength` must be a number from 0 to 100"))?;
            self.strength = v.clamp(0.0, 100.0) as f32;
        }
        if p.get("adjust").is_some() {
            self.adjust = Adjust::from_json(p.get("adjust"))?;
        }
        for (key, _) in SWITCHES {
            match p.get(key) {
                None | Some(Value::Null) => {}
                Some(Value::Bool(b)) => match key {
                    "balance" => self.balance = *b,
                    "lift" => self.lift = *b,
                    _ => self.all = *b,
                },
                Some(_) => return Err(bad(cmd, format!("`{key}` must be true or false"))),
            }
        }
        Ok(self)
    }
}

fn choices_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.fixColors.choices";
    let (now, remembered) = choices_for(s);
    let next = now.clone().with(CMD, p)?;
    let changed = next != now;
    if changed {
        crate::hyprcut_fix_choices::put(s, TOOL, json!(next)).map_err(|e| bad(CMD, format!("the choices were not kept: {e}")))?;
    }
    Ok(json!({
        "choices": next,
        "remembered": remembered || changed,
        "about": SWITCHES.iter().map(|(k, say)| json!({"key": k, "says": say})).collect::<Vec<_>>(),
    }))
}

/// The fix as the choices want it: no white balance without `balance`, no lift without `lift`.
pub fn masked(m: Measured, balance: bool, lift: bool) -> Measured {
    Measured {
        temperature: if balance { m.temperature } else { 0.0 },
        tint: if balance { m.tint } else { 0.0 },
        exposure: if lift { m.exposure } else { 0.0 },
        balanced: m.balanced && balance,
        ..m
    }
}

/// What the measuring found for one clip: its fix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub clip: ClipId,
    pub temperature: f32,
    pub tint: f32,
    pub exposure: f32,
    /// False: nothing white or grey in the shot (or only grass), the colour was left alone.
    pub balanced: bool,
}

/// A footage clip of the sequence, to be measured.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub clip: ClipId,
    /// The frame that is measured: the middle of the clip.
    pub at: Tick,
    /// Its grade was made by hand (a Color Grading without [`MARK`]).
    pub by_hand: bool,
}

/// The footage clips of `seq`: video clips of camera files (not graphics, stills or titles), not on
/// a locked track (his: [`locked`] counts those).
pub fn targets(project: &Project, seq: &Sequence) -> Vec<Target> {
    footage(project, seq).into_iter().filter(|(l, _)| !l).map(|(_, t)| t).collect()
}

/// The footage clips of `seq` on locked tracks: never measured, never graded (AG-05).
pub fn locked(project: &Project, seq: &Sequence) -> usize {
    footage(project, seq).iter().filter(|(l, _)| *l).count()
}

fn footage(project: &Project, seq: &Sequence) -> Vec<(bool, Target)> {
    let mut out = Vec::new();
    for t in &seq.video_tracks {
        for it in t.items.iter().filter(|i| i.enabled && i.duration.0 > 0) {
            let Some(m) = project.item(it.item).and_then(|i| i.as_media()) else { continue };
            let MediaRef::File { path } = &m.media else { continue };
            if role(m.info.kind, path, &[&t.name]) != Role::Footage {
                continue;
            }
            let by_hand = it.effects.iter().any(|e| e.effect == EFFECT && !e.params.contains_key(MARK));
            out.push((t.locked, Target { clip: it.id, at: Tick(it.start.0 + it.duration.0 / 2), by_hand }));
        }
    }
    out
}

/// The film as the measuring sees it: every Color Grading switched off, so a clip is measured as it
/// came from the camera however it is graded now.
pub fn ungraded(project: &Project, seq: ItemId) -> Project {
    let mut p = project.clone();
    if let Some(q) = p.sequence_mut(seq) {
        for it in q.video_tracks.iter_mut().flat_map(|t| t.items.iter_mut()) {
            for e in it.effects.iter_mut().filter(|e| e.effect == EFFECT) {
                e.enabled = false;
            }
        }
    }
    p
}

/// Measures one clip in `ungraded` (from [`ungraded`]). Reads the media.
pub fn measure_one(ungraded: &Project, seq: ItemId, target: &Target, sources: &dyn SourceProvider) -> Option<Measured> {
    let q = ungraded.sequence(seq)?;
    let scale = MEASURE_WIDTH / q.settings.width.max(1) as f32;
    let opts = filmcraft_render::RenderOptions { scale, working_output: true, ..Default::default() };
    let frame = filmcraft_render::render_clip(ungraded, seq, target.clip, target.at, opts, sources)?;
    let b = filmcraft_render::hyprcut_balance::solve(&frame)?;
    Some(Measured { clip: target.clip, temperature: b.temperature, tint: b.tint, exposure: b.exposure, balanced: b.found_grey })
}

/// Measures every target, on [`THREADS`] worker threads. `done` counts the clips measured; set
/// `stop` to end early (what was measured until then is returned). Reads the media: never call it
/// on the UI thread.
pub fn measure(ungraded: &Project, seq: ItemId, targets: &[Target], sources: &dyn SourceProvider, done: &AtomicUsize, stop: &AtomicBool) -> Vec<Measured> {
    let next = AtomicUsize::new(0);
    let mut out: Vec<Measured> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS.min(targets.len()).max(1))
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    while !stop.load(Ordering::Relaxed) {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(t) = targets.get(i) else { break };
                        if let Some(m) = measure_one(ungraded, seq, t, sources) {
                            mine.push(m);
                        }
                        done.fetch_add(1, Ordering::Relaxed);
                    }
                    mine
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    out.sort_by_key(|m| m.clip.0);
    out
}

/// The Color Grading for one clip: its fix with `look` on top at `strength` (0 to 1). None when
/// the effect is unknown (it is built in, so only in a broken build).
pub fn grade(m: &Measured, look: &Look, strength: f32, adjust: Adjust) -> Option<EffectInstance> {
    let mut e = filmcraft_project::find_effect(EFFECT)?.instance();
    let k = strength.clamp(0.0, 1.0) as f64;
    fn put(e: &mut EffectInstance, id: &str, v: ParamValue) {
        let p = e.params.entry(id.to_string()).or_insert_with(|| Param::new(v.clone()));
        p.keyframes.clear();
        p.value = v;
    }
    let mut set = |id: &str, v: ParamValue| put(&mut e, id, v);
    let fix = |id: &str| match id {
        "temperature" => m.temperature as f64,
        "tint" => m.tint as f64,
        "exposure" => m.exposure as f64,
        _ => 0.0,
    };
    for id in ["temperature", "tint", "exposure"] {
        let extra = look.set.iter().find(|(p, _)| *p == id).map_or(0.0, |(_, s)| if let Set::Num(v) = s { *v } else { 0.0 });
        set(id, ParamValue::Float(fix(id) + extra * k));
    }
    for (id, s) in look.set.iter().filter(|(id, _)| !["temperature", "tint", "exposure"].contains(id)) {
        let base = default_of(id);
        let v = match (s, base) {
            (Set::Num(v), Some(ParamValue::Float(d))) => ParamValue::Float(d + (v - d) * k),
            (Set::Tint(c), Some(ParamValue::Color(d))) => {
                let mix = |i: usize| d[i] + (c[i] - d[i]) * k as f32;
                ParamValue::Color([mix(0), mix(1), mix(2), 1.0])
            }
            _ => continue,
        };
        set(id, v);
    }
    let a = adjust;
    for (id, by, lo, hi) in [
        ("temperature", a.warmth as f64 * 0.2, -100.0, 100.0),
        ("exposure", a.brightness as f64 * 0.01, -5.0, 5.0),
        ("contrast", a.contrast as f64 * 0.5, -100.0, 100.0),
        ("saturation", a.colour as f64 * 0.6, 0.0, 200.0),
    ] {
        if by != 0.0 {
            let now = match e.params.get(id).map(|p| p.value.clone()).or_else(|| default_of(id)) {
                Some(ParamValue::Float(v)) => v,
                _ => 0.0,
            };
            put(&mut e, id, ParamValue::Float((now + by).clamp(lo, hi)));
        }
    }
    put(&mut e, "basic_on", ParamValue::Bool(true));
    put(&mut e, "creative_on", ParamValue::Bool(true));
    put(&mut e, MARK, ParamValue::Text(look.id.to_string()));
    Some(e)
}

fn default_of(id: &str) -> Option<ParamValue> {
    filmcraft_project::find_effect(EFFECT)?.instance().params.get(id).map(|p| p.value.clone())
}

fn looks(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({
        "looks": LOOKS.iter().map(|l| json!({"id": l.id, "name": l.name, "about": l.about})).collect::<Vec<_>>(),
        "mine": own_looks(s).iter().map(|o| json!({"id": format!("{MINE}{}", o.name), "name": o.name, "base": o.base, "strength": o.strength, "adjust": o.adjust})).collect::<Vec<_>>(),
        "about": "A look of your own is a built-in look at a strength with the four dials on top; apply it with `hyprcut.fixColors {\"look\": \"mine:NAME\"}`.",
    }))
}

/// The id prefix of a look of one's own in `hyprcut.fixColors`.
pub const MINE: &str = "mine:";
/// The file in the data folder that keeps the looks of one's own, for every film.
const OWN_FILE: &str = crate::hyprcut_settings::LOOKS;

/// A look someone made: a built-in look at a strength, with the dials on top.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OwnLook {
    pub name: String,
    pub base: String,
    pub strength: f32,
    pub adjust: Adjust,
}

/// The data folder the looks of one's own are kept in.
fn own_dir(s: &Session) -> Option<std::path::PathBuf> {
    match &s.persistence {
        Some(p) => Some(p.data_dir.clone()),
        None => Some(s.presets.library_dir()?.parent()?.to_path_buf()),
    }
}

/// The looks of one's own, oldest first; none when the file is missing or unreadable.
pub fn own_looks(s: &Session) -> Vec<OwnLook> {
    own_dir(s).and_then(|d| crate::hyprcut_settings::read(&d, OWN_FILE).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_own(s: &Session, list: &[OwnLook]) -> Result<()> {
    const CMD: &str = "hyprcut.fixColors.saveLook";
    let f = own_dir(s).ok_or_else(|| bad(CMD, "no data folder to keep the look in"))?.join(OWN_FILE);
    let bytes = serde_json::to_vec_pretty(list).map_err(|e| bad(CMD, e.to_string()))?;
    filmcraft_format::atomic_write(&f, &bytes).map_err(|e| bad(CMD, format!("{}: {e}", f.display())))
}

fn save_look(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.fixColors.saveLook";
    let name = p.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("");
    if name.is_empty() || name.chars().count() > 40 {
        return Err(bad(CMD, "`name` must be 1 to 40 characters"));
    }
    let base = p.get("base").and_then(Value::as_str).unwrap_or("fixed");
    let base = look(base).ok_or_else(|| bad(CMD, format!("no built-in look `{base}` to start from")))?;
    let strength = p.get("strength").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(100.0).clamp(0.0, 100.0) as f32;
    let own = OwnLook { name: name.to_string(), base: base.id.to_string(), strength, adjust: Adjust::from_json(p.get("adjust"))? };
    let mut list = own_looks(s);
    let replaced = list.iter().position(|o| o.name.eq_ignore_ascii_case(name));
    match replaced {
        Some(i) => {
            if let Some(slot) = list.get_mut(i) {
                *slot = own.clone();
            }
        }
        None => list.push(own.clone()),
    }
    write_own(s, &list)?;
    Ok(json!({"id": format!("{MINE}{}", own.name), "look": own, "replaced": replaced.is_some()}))
}

fn delete_look(s: &mut Session, p: &Value) -> Result<Value> {
    let name = p.get("name").and_then(Value::as_str).unwrap_or("");
    let name = name.strip_prefix(MINE).unwrap_or(name);
    let mut list = own_looks(s);
    let before = list.len();
    list.retain(|o| !o.name.eq_ignore_ascii_case(name));
    if list.len() == before {
        return Err(bad("hyprcut.fixColors.deleteLook", format!("no look of your own called `{name}`")));
    }
    write_own(s, &list)?;
    Ok(json!({"deleted": name}))
}

fn fix_colors(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.fixColors";
    let (film, _) = choices_for(s);
    // a look named here brings its own strength and dials; the film's choices fill the rest
    let base_choices =
        if p.get("look").is_some() { Choices { look: String::new(), strength: f32::NAN, adjust: Adjust::NONE, ..film.clone() } } else { film.clone() };
    let chosen = base_choices.with(CMD, p)?;
    let id = if chosen.look.is_empty() { "fixed" } else { chosen.look.as_str() };
    let own = match id.strip_prefix(MINE) {
        Some(name) => Some(
            own_looks(s)
                .into_iter()
                .find(|o| o.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| bad(CMD, format!("no look of your own called `{name}`; `hyprcut.fixColors.looks` lists them")))?,
        ),
        None => None,
    };
    let base = own.as_ref().map_or(id, |o| o.base.as_str());
    let look = look(base).ok_or_else(|| bad(CMD, format!("no look `{base}`; `hyprcut.fixColors.looks` lists them")))?;
    let strength = if chosen.strength.is_nan() { own.as_ref().map_or(100.0, |o| o.strength) } else { chosen.strength };
    let strength = (strength / 100.0).clamp(0.0, 1.0);
    let all = chosen.all;
    let adjust = match (p.get("adjust"), &own) {
        (None, Some(o)) if p.get("look").is_some() => o.adjust,
        _ => chosen.adjust,
    };
    let seq = s.state.active_sequence.ok_or_else(|| bad(CMD, "no active sequence"))?;
    let only: Option<Vec<u64>> = p.get("clips").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).collect());
    let q = s.active_sequence().ok_or_else(|| bad(CMD, "no active sequence"))?;
    let mut targets = targets(&s.project, q);
    let mut on_locked: Vec<(bool, Target)> = footage(&s.project, q).into_iter().filter(|(l, _)| *l).collect();
    if let Some(only) = &only {
        targets.retain(|t| only.contains(&t.clip.0));
        on_locked.retain(|(_, t)| only.contains(&t.clip.0));
    }
    let locked_skipped = on_locked.len();
    let by_hand = targets.iter().filter(|t| t.by_hand).count();
    if !all {
        targets.retain(|t| !t.by_hand);
    }
    let measured: Vec<Measured> = match p.get("measured").and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .map(|m| {
                let n = |k: &str| m.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
                match (m.get("clip").and_then(Value::as_u64), n("temperature"), n("tint"), n("exposure")) {
                    (Some(c), Some(t), Some(i), Some(e)) => Ok(Measured {
                        clip: ClipId(c),
                        temperature: t.clamp(-100.0, 100.0) as f32,
                        tint: i.clamp(-100.0, 100.0) as f32,
                        exposure: e.clamp(-5.0, 5.0) as f32,
                        balanced: m.get("balanced").and_then(Value::as_bool).unwrap_or(true),
                    }),
                    _ => Err(bad(CMD, "each of `measured` needs `clip` and finite `temperature`, `tint` and `exposure`")),
                }
            })
            .collect::<Result<_>>()?,
        None => {
            let ungraded = ungraded(&s.project, seq);
            let provider = s.media.provider(s.project.clone(), s.services.clone());
            measure(&ungraded, seq, &targets, &provider, &AtomicUsize::new(0), &AtomicBool::new(false))
        }
    };
    let measured: Vec<Measured> = measured.into_iter().map(|m| masked(m, chosen.balance, chosen.lift)).collect();
    let kept = Choices { look: id.to_string(), strength: strength * 100.0, adjust, ..chosen.clone() };
    if kept != film || crate::hyprcut_fix_choices::get(s, TOOL).is_none() {
        // what it ran with is what the film offers next time; a choice not kept must not stop the fix
        if let Err(e) = crate::hyprcut_fix_choices::put(s, TOOL, json!(kept)) {
            log::warn!("hyprcut: the colour choices were not kept: {e}");
        }
    }
    let grades: Vec<(ClipId, EffectInstance)> = targets
        .iter()
        .filter_map(|t| measured.iter().find(|m| m.clip == t.clip))
        .filter_map(|m| grade(m, look, strength, adjust).map(|g| (m.clip, g)))
        .collect();
    let unmeasured = targets.len() - grades.len();
    if grades.is_empty() {
        return Ok(json!({"look": look.id, "changed": 0, "byHand": by_hand, "unmeasured": unmeasured, "keptColour": 0, "lockedSkipped": locked_skipped}));
    }
    let kept_colour = if chosen.balance { measured.iter().filter(|m| !m.balanced && grades.iter().any(|(c, _)| *c == m.clip)).count() } else { 0 };
    let changed = s.edit_sequence("Fix the Colours", move |q, _, _| {
        let mut n = 0;
        for it in q.video_tracks.iter_mut().filter(|t| !t.locked).flat_map(|t| t.items.iter_mut()) {
            if let Some((_, g)) = grades.iter().find(|(c, _)| *c == it.id) {
                // the grade goes where the first one was, so the effect order stays
                let at = it.effects.iter().position(|e| e.effect == EFFECT).unwrap_or(it.effects.len());
                it.effects.retain(|e| e.effect != EFFECT);
                it.effects.insert(at.min(it.effects.len()), g.clone());
                n += 1;
            }
        }
        Ok(n)
    })?;
    Ok(json!({
        "look": look.id, "strength": strength * 100.0, "changed": changed,
        "byHand": by_hand, "skippedByHand": if all { 0 } else { by_hand },
        "unmeasured": unmeasured, "keptColour": kept_colour, "lockedSkipped": locked_skipped,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> (Session, Vec<u64>) {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let clips: Vec<u64> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|c| c.id.0).collect();
        assert!(clips.len() >= 3, "the demo film has several V1 clips");
        (s, clips)
    }

    fn the_grade(s: &Session, clip: u64) -> Option<EffectInstance> {
        s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effects.iter().find(|e| e.effect == EFFECT).cloned()
    }

    fn num(e: &EffectInstance, id: &str) -> f64 {
        e.param(id).map(|p| p.f64_at(Tick(0))).unwrap()
    }

    fn fixes(clips: &[u64], temperature: f64) -> Value {
        json!(clips.iter().map(|c| json!({"clip": c, "temperature": temperature, "tint": 0.0, "exposure": 0.5})).collect::<Vec<_>>())
    }

    /// The demo film's clips are generated pictures, not camera files: the tests hand the command
    /// its measurements and its clips, as the UI does.
    fn run(s: &mut Session, clips: &[u64], look: &str, strength: f64, all: bool) -> Value {
        s.execute("hyprcut.fixColors", json!({"look": look, "strength": strength, "all": all, "clips": clips, "measured": fixes(clips, -20.0)})).unwrap()
    }

    #[test]
    fn the_look_sits_on_the_fix_and_strength_scales_only_the_look() {
        let m = Measured { clip: ClipId(1), temperature: -20.0, tint: 3.0, exposure: 0.5, balanced: true };
        let warm = look("warm").unwrap();
        let full = grade(&m, warm, 1.0, Adjust::NONE).unwrap();
        let none = grade(&m, warm, 0.0, Adjust::NONE).unwrap();
        assert!(num(&full, "temperature") > num(&none, "temperature"), "the warm look warms on top of the fix");
        assert!((num(&none, "temperature") - -20.0).abs() < 1e-6, "at no strength the fix is left as measured");
        assert!((num(&none, "exposure") - num(&full, "exposure")).abs() < 1e-6, "the strength does not touch the fix's exposure");
        let mono = grade(&m, look("mono").unwrap(), 0.5, Adjust::NONE).unwrap();
        let sat = num(&mono, "saturation");
        assert!(sat > 0.0 && sat < 100.0, "half black and white is between colour and none");
    }

    /// The demo film's media are generated pictures; these tests need camera files. Only the
    /// project's record changes: the command is handed its measurements, so nothing is read.
    fn as_camera_files(s: &mut Session) {
        let p = std::sync::Arc::make_mut(&mut s.project);
        for (i, item) in p.items.values_mut().enumerate() {
            if let Some(m) = item.as_media_mut() {
                m.media = MediaRef::File { path: format!("/mnt/test/footage/clip{i}.mp4") };
                m.info.kind = filmcraft_media::MediaKind::Movie;
            }
        }
    }

    /// AG-05: a clip on a locked track keeps its look; the answer counts it.
    #[test]
    fn a_locked_track_keeps_its_colour_and_the_answer_says_so() {
        let (mut s, clips) = demo();
        as_camera_files(&mut s);
        let seq = s.state.active_sequence.unwrap();
        std::sync::Arc::make_mut(&mut s.project).sequence_mut(seq).unwrap().video_tracks[0].locked = true;
        let before = the_grade(&s, clips[0]);
        let r = run(&mut s, &clips, "warm", 100.0, true);
        assert_eq!(the_grade(&s, clips[0]), before, "the locked clip is not graded");
        assert_eq!(r["changed"], 0);
        assert!(r["lockedSkipped"].as_u64().is_some_and(|n| n >= 1), "the answer says so: {r}");
    }

    #[test]
    fn a_hand_grade_is_left_alone_unless_all_and_a_second_run_replaces_the_first() {
        let (mut s, clips) = demo();
        as_camera_files(&mut s);
        let (a, b) = (clips[0], clips[1]);
        let r = s.execute("effects.apply", json!({"clips": [a], "effect": EFFECT})).unwrap();
        let index = r["applied"][0]["index"].as_u64().unwrap();
        s.execute("effects.setParam", json!({"clip": a, "effect": index, "param": "exposure", "value": 2.0})).unwrap();
        let hand = the_grade(&s, a);
        let mark = |s: &Session, c| the_grade(s, c).and_then(|e| e.params.get(MARK).map(|p| p.value.clone()));

        let r = run(&mut s, &[a, b], "faded", 100.0, false);
        assert_eq!(the_grade(&s, a), hand, "his grade stays");
        assert_eq!(r["skippedByHand"], 1, "and the answer says so");
        assert_eq!(mark(&s, b), Some(ParamValue::Text("faded".into())));
        run(&mut s, &[a, b], "cool", 100.0, false);
        assert_eq!(mark(&s, b), Some(ParamValue::Text("cool".into())), "a grade of ours is replaced by the next run");
        assert_eq!(s.active_sequence().unwrap().find_item(ClipId(b)).unwrap().1.effects.iter().filter(|e| e.effect == EFFECT).count(), 1, "not added twice");
        run(&mut s, &[a, b], "cool", 100.0, true);
        assert!(mark(&s, a).is_some(), "with `all` his grade is replaced too");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(the_grade(&s, a), hand, "one undo gives his grade back");
    }

    #[test]
    fn the_mark_survives_saving_the_film() {
        let m = Measured { clip: ClipId(1), temperature: 0.0, tint: 0.0, exposure: 0.0, balanced: true };
        let e = grade(&m, look("bright").unwrap(), 1.0, Adjust::NONE).unwrap();
        let back: EffectInstance = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back.params.get(MARK).map(|p| p.value.clone()), Some(ParamValue::Text("bright".into())));
    }

    #[test]
    fn an_unknown_look_is_refused() {
        let (mut s, _) = demo();
        assert!(s.execute("hyprcut.fixColors", json!({"look": "sepia-ish"})).is_err());
    }

    #[test]
    fn the_dials_go_on_top_of_the_look_whatever_its_strength() {
        let m = Measured { clip: ClipId(1), temperature: 0.0, tint: 0.0, exposure: 0.0, balanced: true };
        let bright = look("bright").unwrap();
        let warmer = Adjust { warmth: 50.0, brightness: -50.0, ..Adjust::NONE };
        for k in [0.0, 1.0] {
            let plain = grade(&m, bright, k, Adjust::NONE).unwrap();
            let dialled = grade(&m, bright, k, warmer).unwrap();
            assert!(num(&dialled, "temperature") > num(&plain, "temperature"), "warmth warms at strength {k}");
            assert!(num(&dialled, "exposure") < num(&plain, "exposure"), "brightness down darkens at strength {k}");
            assert!((num(&dialled, "contrast") - num(&plain, "contrast")).abs() < 1e-9, "an untouched dial changes nothing");
        }
        let grey = grade(&m, look("mono").unwrap(), 1.0, Adjust { colour: -100.0, ..Adjust::NONE }).unwrap();
        assert!(num(&grey, "saturation") >= 0.0, "a dial never pushes a value out of its range");
    }

    #[test]
    fn a_look_of_ones_own_is_kept_on_disk_and_applies_like_its_parts() {
        let dir = std::env::temp_dir().join(format!("hyprcut-own-looks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut s, clips) = demo();
        s.presets.set_dir(&dir);
        as_camera_files(&mut s);
        let adjust = json!({"warmth": 40.0, "contrast": -20.0});
        s.execute("hyprcut.fixColors.saveLook", json!({"name": "Old barn", "base": "faded", "strength": 60.0, "adjust": adjust})).unwrap();

        let mut fresh = Session::default();
        fresh.presets.set_dir(&dir);
        let listed = fresh.execute("hyprcut.fixColors.looks", json!({})).unwrap();
        assert_eq!(listed["mine"][0]["id"], "mine:Old barn", "a new session finds it");

        let (a, b) = (clips[0], clips[1]);
        let m = fixes(&[a, b], -20.0);
        s.execute("hyprcut.fixColors", json!({"look": "mine:old barn", "clips": [a], "measured": m})).unwrap();
        s.execute("hyprcut.fixColors", json!({"look": "faded", "strength": 60.0, "adjust": adjust, "clips": [b], "measured": m})).unwrap();
        let (ga, gb) = (the_grade(&s, a).unwrap(), the_grade(&s, b).unwrap());
        for id in ["temperature", "contrast", "faded_film", "exposure"] {
            assert!((num(&ga, id) - num(&gb, id)).abs() < 1e-9, "{id}: the saved look grades like its parts");
        }
        s.execute("hyprcut.fixColors.deleteLook", json!({"name": "Old barn"})).unwrap();
        assert!(s.execute("hyprcut.fixColors", json!({"look": "mine:Old barn", "clips": [a], "measured": m})).is_err(), "gone once deleted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_the_balance_choice_the_cast_stays_and_the_lift_still_comes() {
        let m = Measured { clip: ClipId(1), temperature: -20.0, tint: 3.0, exposure: 0.5, balanced: true };
        let fixed = look("fixed").unwrap();
        let both = grade(&m, fixed, 1.0, Adjust::NONE).unwrap();
        let no_cast = grade(&masked(m, false, true), fixed, 1.0, Adjust::NONE).unwrap();
        assert!(num(&no_cast, "temperature").abs() < num(&both, "temperature").abs(), "the cast is left in");
        assert!((num(&no_cast, "exposure") - num(&both, "exposure")).abs() < 1e-9, "the lift still comes");
        let no_lift = grade(&masked(m, true, false), fixed, 1.0, Adjust::NONE).unwrap();
        assert!(num(&no_lift, "exposure") < num(&both, "exposure"), "a dark shot stays dark");
    }

    #[test]
    fn the_film_remembers_what_it_ran_with_and_an_agent_gets_the_same() {
        let dir = std::env::temp_dir().join(format!("hyprcut-color-choices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut s, clips) = demo();
        s.presets.set_dir(&dir);
        s.path = Some("/mnt/test/cabin.fcproj".into());
        as_camera_files(&mut s);
        let a = clips[0];
        s.execute("hyprcut.fixColors", json!({"look": "warm", "strength": 40.0, "balance": false, "clips": [a], "measured": fixes(&[a], -20.0)})).unwrap();
        let back = s.execute("hyprcut.fixColors.choices", json!({})).unwrap();
        assert_eq!(back["choices"]["look"], "warm");
        assert_eq!(back["choices"]["balance"], false, "the cast choice is kept for this film");
        // a run that names nothing gets the film's choices: the cast stays on
        s.execute("hyprcut.fixColors", json!({"clips": [a], "measured": fixes(&[a], -20.0)})).unwrap();
        let g = the_grade(&s, a).unwrap();
        assert_eq!(g.params.get(MARK).map(|p| p.value.clone()), Some(ParamValue::Text("warm".into())));
        s.execute("hyprcut.fixColors", json!({"balance": true, "clips": [a], "measured": fixes(&[a], -20.0)})).unwrap();
        let balanced = the_grade(&s, a).unwrap();
        assert!(num(&g, "temperature") > num(&balanced, "temperature"), "the film's run took no cast off; one asking for it did");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
