// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork: the lean film file (AF-9, `docs/hyprcut/af9-lean-2026-12-18.md`).
//!
//! A lean `.tokigami` is the same film as a `.fcproj`, written for a reader (an agent, `git diff`):
//!
//! - **Our own header.** `{"format": "tokigami.film", "version": 1, "schema_version": N, ...}`.
//!   FilmCraft's reader refuses it ("not a project"): "Save a FilmCraft copy" writes a stock
//!   `.fcproj` for that.
//! - **Defaults left out.** A struct field whose value is what the type fills in when the field is
//!   missing is not written. Which fields and which values is asked of the types themselves
//!   ([`crate::hyprcut_schema_trace`]): a field is left out of a walk and the type's answer read
//!   back. A clip's standard effects (Motion, Opacity, Time Remapping; Volume, Channel Volume,
//!   Panner) at their defaults are left out too; the header holds those defaults and says which
//!   objects are clips that carry them (`standard_effects`).
//! - **Times in seconds.** Ticks (254 016 000 000 a second) stay the unit inside the editor; the
//!   file says `"start": 4.04`. The header lists where (`seconds`, path endings like
//!   `markers/*/start`, `*` for any list index or map key), so the reader needs no types and reads a
//!   film written by any schema. A decimal has at most 12 places, which always lands back on its own
//!   tick (a tick is 3.9e-12 s): the conversion is exact both ways for every rate.
//!
//! The reader ([`expand`]) turns a lean film back into FilmCraft's envelope, which the stock decoder
//! then reads (defaults come back from the types, as for any FilmCraft film). The writer ([`write`])
//! proves every film it writes: it reads its own bytes back and compares the film with the one it
//! was given, or refuses (the caller then writes the plain FilmCraft envelope).

use crate::hyprcut_schema_trace::{self as trace, Ctx, Kind, LeanRec, Mode};
use filmcraft_project::Project;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

/// The `format` of a lean film.
pub const FORMAT: &str = "tokigami.film";
/// The lean layout this build writes. A film from a newer one is refused, not misread.
pub const VERSION: u32 = 1;
const TPS: i128 = filmcraft_time::TICKS_PER_SECOND as i128;
/// Decimal places a time is written with at most: enough for every tick to come back exactly.
const MAX_PLACES: u32 = 12;
/// `i64` fields that are not times (all other `i64` fields of the film are ticks).
pub const NOT_TIMES: &[(&str, &str)] = &[("FrameRate", "num"), ("FrameRate", "den"), ("ProjectSettings", "default_transition_duration_frames")];
/// The clip type whose `effects` start with the standard effects.
const CLIP: &str = "TrackItem";

// ---------------------------------------------------------------- times

/// A tick count as seconds: the shortest decimal (at most 12 places, always with a point) that
/// [`seconds_to_ticks`] reads back as exactly `ticks`.
pub fn ticks_to_seconds(ticks: i64) -> String {
    let t = i128::from(ticks);
    for places in 0..=MAX_PLACES {
        let scale = 10i128.pow(places);
        let n = div_round(t * scale, TPS);
        if div_round(n * TPS, scale) == t {
            return decimal(n, places);
        }
    }
    // unreachable for 12 places (half a 1e-12 step is 0.13 of a tick), kept total
    decimal(div_round(t * 10i128.pow(MAX_PLACES), TPS), MAX_PLACES)
}

/// A JSON number of seconds (`4`, `4.04`, `-0.5`, `1e-3`) as the nearest tick, halves away from
/// zero. Exact: no floating point. `None` for text that is not a number or out of range.
pub fn seconds_to_ticks(text: &str) -> Option<i64> {
    let (neg, rest) = match text.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, text),
    };
    let (mantissa, exp) = match rest.find(['e', 'E']) {
        Some(i) => (&rest[..i], rest[i + 1..].parse::<i32>().ok()?),
        None => (rest, 0),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) || mantissa.ends_with('.') {
        return None;
    }
    let digits = format!("{int}{frac}");
    let digits = digits.trim_start_matches('0');
    // value = digits * 10^(exp - frac.len())
    let shift = i64::from(exp) - i64::try_from(frac.len()).ok()?;
    if digits.is_empty() {
        return Some(0);
    }
    if digits.len() > 30 {
        return None;
    }
    let n: i128 = digits.parse().ok()?;
    let t = if shift >= 0 {
        let p = 10i128.checked_pow(u32::try_from(shift).ok()?)?;
        n.checked_mul(p)?.checked_mul(TPS)?
    } else {
        let p = 10i128.checked_pow(u32::try_from(-shift).ok()?)?;
        div_round(n.checked_mul(TPS)?, p)
    };
    let t = if neg { -t } else { t };
    i64::try_from(t).ok()
}

/// `a / b` rounded to the nearest integer, halves away from zero (`b > 0`).
fn div_round(a: i128, b: i128) -> i128 {
    let q = a / b;
    let r = a % b;
    if 2 * r.abs() >= b { q + a.signum() } else { q }
}

fn decimal(n: i128, places: u32) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let n = n.unsigned_abs();
    let scale = 10u128.pow(places);
    let (int, frac) = (n / scale, n % scale);
    if places == 0 { format!("{sign}{int}.0") } else { format!("{sign}{int}.{frac:0width$}", width = places as usize) }
}

// ---------------------------------------------------------------- path patterns

/// One `seconds` or `clips` pattern: path segments, `*` for any. A leading `/` anchors it at
/// `/project`; otherwise it matches the end of a path.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Pattern {
    anchored: bool,
    segs: Vec<String>,
}

impl Pattern {
    fn parse(text: &str) -> Pattern {
        let (anchored, rest) = match text.strip_prefix('/') {
            Some(r) => (true, r),
            None => (false, text),
        };
        Pattern { anchored, segs: rest.split('/').map(str::to_string).collect() }
    }

    fn text(&self) -> String {
        format!("{}{}", if self.anchored { "/" } else { "" }, self.segs.join("/"))
    }

    /// `path`: segments under `/project`.
    fn matches<S: AsRef<str>>(&self, path: &[S]) -> bool {
        if self.segs.len() > path.len() || (self.anchored && self.segs.len() != path.len()) {
            return false;
        }
        let tail = &path[path.len() - self.segs.len()..];
        self.segs.iter().zip(tail).all(|(p, s)| p == "*" || p == s.as_ref())
    }
}

fn any_match<S: AsRef<str>>(patterns: &[Pattern], path: &[S]) -> bool {
    patterns.iter().any(|p| p.matches(path))
}

/// The shortest path endings that match every path in `yes` and none in `no`. `yes` paths are
/// generic (`*` where a segment is data), `no` paths concrete.
fn endings(yes: &[Vec<String>], no: &[Vec<String>]) -> Vec<Pattern> {
    endings_by(yes, |p| no.iter().any(|n| p.matches(n)))
}

/// [`endings`] where `blocked` says whether a pattern matches a path it must not.
fn endings_by(yes: &[Vec<String>], blocked: impl Fn(&Pattern) -> bool) -> Vec<Pattern> {
    let mut out: BTreeSet<Pattern> = BTreeSet::new();
    for g in yes {
        if out.iter().any(|p| p.matches(g)) {
            continue;
        }
        out.insert(candidates(g).find(|p| !blocked(p)).unwrap_or(Pattern { anchored: true, segs: g.clone() }));
    }
    out.into_iter().collect()
}

/// The endings of `g` [`endings`] may pick, shortest first.
fn candidates(g: &[String]) -> impl Iterator<Item = Pattern> + '_ {
    (1..=g.len()).map(|k| Pattern { anchored: k == g.len(), segs: g[g.len() - k..].to_vec() })
}

/// Each item of `items` once, in the order it first comes.
fn first_each<T: Eq + std::hash::Hash + Clone>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|t| seen.insert(t.clone())).collect()
}

/// A JSON Pointer's segments, unescaped (RFC 6901).
fn segments(pointer: &str) -> Vec<String> {
    pointer.split('/').skip(1).map(unescape).collect()
}

fn pointer(segs: &[String]) -> String {
    segs.iter().map(|s| format!("/{}", s.replace('~', "~0").replace('/', "~1"))).collect()
}

// ---------------------------------------------------------------- number rewriting

/// Rewrite the numbers under `/project` whose path `matches`, with `f`; everything else is copied
/// byte for byte. `None` when the text is not JSON this scanner follows or `f` refuses a number.
fn rewrite_numbers(text: &str, patterns: &[Pattern], f: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    /// A key as written (its byte range in `text`), or decoded when it holds an escape.
    #[derive(Clone)]
    enum Key {
        None,
        At(usize, usize),
        Owned(String),
    }
    enum Frame {
        Object(Key),
        Array(usize),
    }
    // the segment a frame adds to the path, compared without building it
    let seg_is = |fr: &Frame, seg: &str| -> bool {
        match fr {
            Frame::Object(Key::None) => seg.is_empty(),
            Frame::Object(Key::At(a, z)) => &text[*a..*z] == seg,
            Frame::Object(Key::Owned(k)) => k == seg,
            Frame::Array(index) => index_is(*index, seg),
        }
    };
    // the path is `/project/...` and its part under `/project` matches a pattern
    let wanted = |stack: &[Frame]| -> bool {
        let Some((first, path)) = stack.split_first() else { return false };
        seg_is(first, "project")
            && patterns.iter().any(|p| {
                p.segs.len() <= path.len()
                    && (!p.anchored || p.segs.len() == path.len())
                    && p.segs.iter().zip(&path[path.len() - p.segs.len()..]).all(|(s, fr)| s == "*" || seg_is(fr, s))
            })
    };
    let path_text = |stack: &[Frame]| -> String {
        let segs: Vec<String> = stack
            .iter()
            .map(|fr| match fr {
                Frame::Object(Key::None) => String::new(),
                Frame::Object(Key::At(a, z)) => text[*a..*z].to_string(),
                Frame::Object(Key::Owned(k)) => k.clone(),
                Frame::Array(index) => index.to_string(),
            })
            .collect();
        pointer(&segs)
    };
    let b = text.as_bytes();
    // a number is looked at only when its own key could end a pattern
    let any_last = patterns.iter().any(|p| p.segs.last().is_none_or(|l| l == "*"));
    let lasts: HashSet<&str> = patterns.iter().filter_map(|p| p.segs.last().map(String::as_str)).collect();
    let mut out = String::with_capacity(text.len());
    let mut stack: Vec<Frame> = Vec::new();
    let mut i = 0;
    let mut last = 0;
    // whether the next string in an object is a key
    let mut expect_key = false;
    while i < b.len() {
        match b[i] {
            b'{' => {
                stack.push(Frame::Object(Key::None));
                expect_key = true;
                i += 1;
            }
            b'[' => {
                stack.push(Frame::Array(0));
                expect_key = false;
                i += 1;
            }
            b'}' | b']' => {
                stack.pop();
                expect_key = false;
                i += 1;
            }
            b',' => {
                match stack.last_mut() {
                    Some(Frame::Object(_)) => expect_key = true,
                    Some(Frame::Array(index)) => *index += 1,
                    None => return Err("a comma outside any object or list".into()),
                }
                i += 1;
            }
            b':' => {
                expect_key = false;
                i += 1;
            }
            b'"' => {
                let start = i + 1;
                let mut escaped = false;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        escaped = true;
                        i += 1;
                    }
                    i += 1;
                }
                if i >= b.len() {
                    return Err("a string that does not end".into());
                }
                if expect_key && let Some(Frame::Object(key)) = stack.last_mut() {
                    *key =
                        if escaped { Key::Owned(serde_json::from_str::<String>(&text[start - 1..=i]).map_err(|e| e.to_string())?) } else { Key::At(start, i) };
                }
                i += 1;
            }
            c if c == b'-' || c.is_ascii_digit() => {
                let start = i;
                while i < b.len() && matches!(b[i], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    i += 1;
                }
                let worth = any_last
                    || match stack.last() {
                        Some(Frame::Object(Key::At(a, z))) => lasts.contains(&text[*a..*z]),
                        Some(Frame::Object(Key::Owned(k))) => lasts.contains(k.as_str()),
                        _ => false,
                    };
                if !worth {
                    continue;
                }
                if wanted(&stack) {
                    let num = &text[start..i];
                    let new = f(num).ok_or_else(|| format!("`{num}` at {} is not a time", path_text(&stack)))?;
                    out.push_str(&text[last..start]);
                    out.push_str(&new);
                    last = i;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&text[last..]);
    Ok(out)
}

/// Whether `seg` is how a list index is written: `index.to_string() == seg`, without the string.
fn index_is(index: usize, seg: &str) -> bool {
    !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()) && (seg == "0" || !seg.starts_with('0')) && seg.parse::<usize>().ok() == Some(index)
}

// ---------------------------------------------------------------- reader

/// Whether a FilmCraft build's reader takes `bytes` (stock's decoder, without our lean reader).
pub fn filmcraft_reads(bytes: &[u8]) -> bool {
    craft_fcproj_format::decode::<Project>(bytes).is_ok()
}

/// Whether `bytes` are a lean film (our header). Our writer puts `format` first, so the start
/// answers at once. A tool that rewrote the film may have put its keys in another order (JSON
/// keys have none); then the top-level `format` itself is read, but only when the name occurs at
/// all, so a `.fcproj` costs one byte search and no second parse.
pub fn is_lean(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(256)];
    let head = String::from_utf8_lossy(head);
    let compact: String = head.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.starts_with(&format!("{{\"format\":\"{FORMAT}\"")) {
        return true;
    }
    if compact.starts_with("{\"format\":\"") {
        return false; // the top-level format is first and names another (a stock .fcproj): no scan (SP-11 B24)
    }
    #[derive(serde::Deserialize)]
    struct Format {
        format: Option<String>,
    }
    bytes.windows(FORMAT.len()).any(|w| w == FORMAT.as_bytes())
        && serde_json::from_slice::<Format>(bytes).ok().and_then(|f| f.format).as_deref() == Some(FORMAT)
}

/// A lean film as FilmCraft's envelope (compact JSON), or `None` when `bytes` are not a lean film.
pub fn expand_if_lean(bytes: &[u8]) -> Result<Option<Vec<u8>>, crate::FormatError> {
    if !is_lean(bytes) {
        return Ok(None);
    }
    expand(bytes).map(Some).map_err(crate::FormatError::Corrupt)
}

/// A lean film as FilmCraft's envelope (compact JSON).
pub fn expand(bytes: &[u8]) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&expand_value(bytes)?).map_err(|e| e.to_string())
}

/// A lean film as FilmCraft's envelope, as JSON values ([`expand`] before it is written out).
fn expand_value(bytes: &[u8]) -> Result<Value, String> {
    /// The header alone: the project is skipped over, not built.
    #[derive(serde::Deserialize)]
    struct Header {
        version: Option<u64>,
        /// Required (RE-17, A56): without it a film's seconds would be read as ticks.
        seconds: Option<Vec<String>>,
    }
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
    let header: Header = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let version = header.version.ok_or("a Tokigami film without its `version`")?;
    if version > u64::from(VERSION) {
        return Err(format!("a Tokigami film of layout version {version}, from a newer Tokigami (this one reads up to {VERSION})"));
    }
    let seconds = header.seconds.ok_or("a Tokigami film without its `seconds` list (where its times are in seconds)")?;
    let seconds: Vec<Pattern> = seconds.iter().map(|p| Pattern::parse(p)).collect();
    // the times back to ticks, on the text (exact: no floating point), then read again
    let text = rewrite_numbers(text, &seconds, |n| seconds_to_ticks(n).map(|t| t.to_string()))?;
    let mut doc: Value = serde_json::from_str(&text).map_err(|e| format!("not JSON: {e}"))?;
    let schema_version = doc.get("schema_version").cloned().ok_or("a Tokigami film without its `schema_version`")?;
    let standard = doc.get("standard_effects").cloned().unwrap_or(Value::Null);
    let project = doc.get_mut("project").map(Value::take).ok_or("a Tokigami film without its `project`")?;
    let mut project = project;
    restore_standard_effects(&mut project, &standard)?;
    let mut env = Map::new();
    env.insert("format".into(), json!(crate::FORMAT_ID));
    env.insert("schema_version".into(), schema_version);
    if let Some(g) = doc.get("generator") {
        env.insert("generator".into(), g.clone());
    }
    env.insert("project".into(), project);
    if let Some(v) = doc.get("view").filter(|v| !v.is_null()) {
        env.insert("view".into(), v.clone());
    }
    Ok(Value::Object(env))
}

/// The marker on a clip whose effects are written whole (they do not start with the standard ones).
const AS_WRITTEN: &str = "effects_as_written";

fn restore_standard_effects(project: &mut Value, standard: &Value) -> Result<(), String> {
    let Some(kinds) = standard.as_object() else { return Ok(()) };
    for spec in kinds.values() {
        let clips: Vec<Pattern> =
            spec.get("clips").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(Pattern::parse).collect()).unwrap_or_default();
        let effects: Vec<Value> = spec.get("effects").and_then(Value::as_array).cloned().unwrap_or_default();
        if clips.is_empty() || effects.is_empty() {
            continue;
        }
        visit_objects(project, &mut |path, obj| {
            if !any_match(&clips, path) {
                return;
            }
            if obj.remove(AS_WRITTEN).is_some() {
                return;
            }
            let list = obj.entry("effects").or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(list) = list {
                for (i, d) in effects.iter().enumerate() {
                    let id = d.get("effect");
                    if list.get(i).and_then(|e| e.get("effect")) != id {
                        list.insert(i.min(list.len()), d.clone());
                    }
                }
            }
        });
    }
    Ok(())
}

/// Every object under `v` (and `v`), with its path of segments.
fn visit_objects(v: &mut Value, f: &mut dyn FnMut(&[String], &mut Map<String, Value>)) {
    visit_objects_at(v, &mut Vec::new(), 0, f);
}

/// [`visit_objects`] at `path[..depth]`; the strings past `depth` are kept for their capacity.
fn visit_objects_at(v: &mut Value, path: &mut Vec<String>, depth: usize, f: &mut dyn FnMut(&[String], &mut Map<String, Value>)) {
    match v {
        Value::Object(o) => {
            f(&path[..depth], o);
            for (k, c) in o.iter_mut() {
                set_segment(path, depth, k);
                visit_objects_at(c, path, depth + 1, f);
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter_mut().enumerate() {
                set_index(path, depth, i);
                visit_objects_at(c, path, depth + 1, f);
            }
        }
        _ => {}
    }
}

/// Make `path[depth]` say `seg` (the strings before it stay).
fn set_segment(path: &mut Vec<String>, depth: usize, seg: &str) {
    match path.get_mut(depth) {
        Some(s) => {
            s.clear();
            s.push_str(seg);
        }
        None => path.push(seg.to_string()),
    }
}

/// Make `path[depth]` say list index `index`.
fn set_index(path: &mut Vec<String>, depth: usize, index: usize) {
    use std::fmt::Write as _;
    if path.len() <= depth {
        path.push(String::new());
    }
    if let Some(s) = path.get_mut(depth) {
        s.clear();
        let _ = write!(s, "{index}");
    }
}

// ---------------------------------------------------------------- writer

/// What the types say once per process: which fields may be left out (the reader does not need
/// them), by type key.
struct Types {
    optional: HashSet<(String, String)>,
}

fn types() -> &'static Types {
    static TYPES: OnceLock<Types> = OnceLock::new();
    TYPES.get_or_init(|| {
        let ctx = Ctx::new(Mode::Explore);
        let explored = trace::explore::<Project>(&ctx, 4000);
        let mut optional = HashSet::new();
        if explored.finished {
            for t in &ctx.reg.borrow().types {
                if let Kind::Struct(def) = &t.kind {
                    for f in def.fields.iter().filter(|f| f.probed && !f.required && !def.aliases.iter().any(|(a, _)| *a == f.name)) {
                        optional.insert((t.key.clone(), f.name.to_string()));
                    }
                }
            }
        }
        Types { optional }
    })
}

/// Each optional field's default as the type fills it in, learned from films as they are written
/// (`None`: it differed between places, so it is never left out).
type Defaults = HashMap<String, HashMap<String, Option<Value>>>;

fn defaults() -> &'static Mutex<Defaults> {
    static D: OnceLock<Mutex<Defaults>> = OnceLock::new();
    D.get_or_init(Mutex::default)
}

fn known(d: &Defaults, (ty, field): &(String, String)) -> bool {
    d.get(ty).is_some_and(|m| m.contains_key(field))
}

/// Walk `project` as the types read it, leaving out `hide`.
fn walk(project: &Value, hide: HashSet<(String, String)>) -> Result<(Project, LeanRec, Vec<String>), (String, String)> {
    let ctx = Ctx::new(Mode::Validate);
    *ctx.lean.borrow_mut() = Some(LeanRec { hide, ..LeanRec::default() });
    let (p, _) = trace::walk::<Project>(&ctx, project)?;
    let rec = ctx.lean.borrow_mut().take().unwrap_or_default();
    let keys = ctx.reg.borrow().types.iter().map(|t| t.key.clone()).collect();
    Ok((p, rec, keys))
}

fn type_name(keys: &[String], ty: usize) -> &str {
    keys.get(ty).and_then(|k| k.split(':').nth(1)).unwrap_or("")
}

/// Learn the defaults of every optional field `project` holds that is not known yet, then walk it
/// once more as it is. Returns that last walk: the film as the types read it, and what it saw.
fn learn(project: &Value) -> Result<(Project, LeanRec, Vec<String>), String> {
    let optional = &types().optional;
    let mut failed: HashSet<(String, String)> = HashSet::new();
    for _ in 0..24 {
        let hide: HashSet<(String, String)> = {
            let d = defaults().lock().map_err(|_| "defaults poisoned")?;
            optional.iter().filter(|k| !known(&d, k) && !failed.contains(*k)).cloned().collect()
        };
        let (p, rec, keys) = match walk(project, hide) {
            Ok(w) => w,
            Err((path, msg)) => {
                // a type needs what it was told it does not: never hide that struct's fields again
                let (_, rec, keys) = walk(project, HashSet::new()).map_err(|(p, m)| format!("{p}: {m}"))?;
                let inside = |p: &str| path == p || (path.starts_with(p) && path.as_bytes().get(p.len()) == Some(&b'/'));
                let Some((_, ty)) = rec.structs.iter().filter(|(p, _)| inside(p)).max_by_key(|(p, _)| p.len()) else { return Err(format!("{path}: {msg}")) };
                let key = keys.get(*ty).cloned().unwrap_or_default();
                let before = failed.len();
                failed.extend(optional.iter().filter(|(k, _)| *k == key).cloned());
                if failed.len() == before {
                    return Err(format!("{path}: {msg}"));
                }
                continue;
            }
        };
        if rec.hidden.is_empty() {
            return Ok((p, rec, keys));
        }
        let filled = serde_json::to_value(&p).map_err(|e| e.to_string())?;
        let mut d = defaults().lock().map_err(|_| "defaults poisoned")?;
        for (path, ty, field) in &rec.hidden {
            let m = d.entry(keys.get(*ty).cloned().unwrap_or_default()).or_default();
            let got = filled.pointer(path).and_then(|o| o.get(*field)).cloned();
            match m.get(*field) {
                None => {
                    m.insert(field.to_string(), got);
                }
                Some(Some(v)) if Some(v) != got.as_ref() => {
                    m.insert(field.to_string(), None);
                }
                _ => {}
            }
        }
    }
    Err("the defaults did not settle".into())
}

/// A lean film from the stock encoder's compact bytes, laid out for reading. Refused (`Err`) when
/// it does not read back as the same film.
pub fn write(compact: &[u8]) -> Result<Vec<u8>, String> {
    let mut original: Value = serde_json::from_slice(compact).map_err(|e| e.to_string())?;
    let Some(env) = original.as_object_mut() else { return Err("not a film".into()) };
    if env.get("format").and_then(Value::as_str) != Some(crate::FORMAT_ID) {
        return Err("not a FilmCraft envelope".into());
    }
    let mut project = env.remove("project").ok_or("no project")?;
    let env = &*env;

    // 1. fields at their defaults, out (one walk as the types read the film gives every path)
    let (want, rec, keys) = learn(&project)?;
    // what each clip's standard effects come to, decided on the film as given
    let plans = plan_standard_effects(&project, &rec, &keys);
    let named: PathSet = rec.named_keys.iter().map(String::as_str).collect();
    let struct_at: PathMap<usize> = rec.structs.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    let mut found: PathMap<usize> = PathMap::default();
    let mut uniq: Generics = Generics::default();
    {
        let d = defaults().lock().map_err(|_| "defaults poisoned")?;
        let i64s: PathSet = rec.i64s.iter().map(String::as_str).collect();
        // by type index: the fields with one learnt default, and that default
        let by_type: Vec<Vec<(&str, &Value)>> =
            keys.iter().map(|k| d.get(k).map(|m| m.iter().filter_map(|(f, v)| Some((f.as_str(), v.as_ref()?))).collect()).unwrap_or_default()).collect();
        let mut walk = StripWalk {
            defaults: &by_type,
            keys: &keys,
            named: &named,
            struct_at: &struct_at,
            i64s: &i64s,
            found: &mut found,
            uniq: &mut uniq,
            scratch: Vec::new(),
            ptr: String::new(),
            segs: Vec::new(),
            names: Vec::new(),
            structs: Vec::new(),
        };
        walk.value(&mut project, 0);
    }

    // 2. times: the paths of every tick still written, as path endings
    let mut time_paths: PathSet = PathSet::default();
    let times: Vec<Vec<String>> = first_each(rec.i64s.iter().filter_map(|p| {
        let g = found.get(p.as_str())?;
        time_paths.insert(p.as_str());
        Some(*g)
    }))
    .into_iter()
    .filter_map(|g| uniq.list.get(g).cloned())
    .collect();
    // the other numbers a pattern could match: those whose own key ends a time's path
    let any_last = times.iter().any(|t| t.last().is_none_or(|l| l == "*"));
    let lasts: HashSet<&str> = times.iter().filter_map(|t| t.last().map(String::as_str)).collect();
    let mut others: Vec<Vec<String>> = Vec::new();
    number_paths(&project, &mut String::new(), &mut |p| {
        let last = p.rsplit('/').next().unwrap_or("");
        if (any_last || lasts.contains(last) || last.contains('~')) && !time_paths.contains(p) {
            others.push(segments(p));
        }
    });
    let seconds = endings(&times, &others);

    // 3. standard effects at their defaults, out (after the times: it changes list indices)
    let (standard, as_written) = strip_standard_effects(&mut project, &plans, &rec, &keys)?;
    for p in &as_written {
        if let Some(Value::Object(clip)) = project.pointer_mut(p) {
            clip.insert(AS_WRITTEN.into(), Value::Bool(true));
        }
    }

    // 4. the file: our header, then the project, then the view
    let project_text = serde_json::to_string(&project).map_err(|e| e.to_string())?;
    let mut text = String::with_capacity(project_text.len() + 4096);
    text.push_str(&format!("{{\"format\":{},\"version\":{VERSION}", json!(FORMAT)));
    text.push_str(&format!(",\"schema_version\":{}", env.get("schema_version").cloned().unwrap_or(json!(crate::SCHEMA_VERSION))));
    if let Some(g) = env.get("generator") {
        text.push_str(&format!(",\"generator\":{g}"));
    }
    text.push_str(&format!(",\"seconds\":{}", json!(seconds.iter().map(Pattern::text).collect::<Vec<_>>())));
    if !standard.as_object().is_some_and(Map::is_empty) {
        text.push_str(&format!(",\"standard_effects\":{standard}"));
    }
    text.push_str(",\"project\":");
    text.push_str(&project_text);
    if let Some(v) = env.get("view") {
        text.push_str(&format!(",\"view\":{v}"));
    }
    text.push('}');
    let text = rewrite_numbers(&text, &seconds, |n| n.parse::<i64>().ok().map(ticks_to_seconds))?;
    let lean = crate::hyprcut_readable::layout(text.as_bytes());

    // 5. proof: it reads back as the same film
    // the types read the expanded film as they read the one given (the reader's own repairs, which
    // run on every open, are left out on both sides)
    // (from the expanded values: writing them out and parsing them again gives the same values)
    let back: craft_fcproj_format::EnvelopeIn<Project> = serde_json::from_value(expand_value(&lean)?).map_err(|e| format!("does not read back: {e}"))?;
    // the film's own equality: a film read twice from one file compares equal
    let same = back.project == want
        && back.generator.as_deref() == env.get("generator").and_then(Value::as_str)
        && back.view.as_ref() == env.get("view").filter(|v| !v.is_null());
    if !same {
        return Err("does not read back as the same film".into());
    }
    Ok(lean)
}

/// A hasher for path strings: a word at a time (the default hasher is made to resist chosen keys,
/// which a film's own paths are not, and costs several times more on long ones).
#[derive(Default, Clone, Copy)]
struct PathHasher(u64);

impl std::hash::Hasher for PathHasher {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.add(u64::from_le_bytes(*w));
        }
        for b in rest {
            self.add(u64::from(*b));
        }
    }

    fn write_u8(&mut self, b: u8) {
        self.add(u64::from(b));
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

impl PathHasher {
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

type PathBuild = std::hash::BuildHasherDefault<PathHasher>;
type PathSet<'k> = HashSet<&'k str, PathBuild>;
type PathMap<'k, V> = HashMap<&'k str, V, PathBuild>;

/// Generic paths, each kept once, by index.
#[derive(Default)]
struct Generics {
    list: Vec<Vec<String>>,
    at: HashMap<Vec<String>, usize, PathBuild>,
}

impl Generics {
    fn index(&mut self, g: &[String]) -> usize {
        if let Some(i) = self.at.get(g) {
            return *i;
        }
        let i = self.list.len();
        self.list.push(g.to_vec());
        self.at.insert(g.to_vec(), i);
        i
    }
}

/// One walk over the film, top down: each struct's fields at their learnt defaults out (before its
/// fields are walked, so nothing inside a field left out is looked at), and each `i64` the types
/// read that is still written and is a time, with its [`generic`] path. The same as a
/// `pointer_mut` per struct and a `pointer` per `i64`, at one visit per value.
struct StripWalk<'b, 'k> {
    /// By type index: (field, its learnt default).
    defaults: &'b [Vec<(&'b str, &'b Value)>],
    keys: &'b [String],
    named: &'b PathSet<'k>,
    struct_at: &'b PathMap<'k, usize>,
    i64s: &'b PathSet<'k>,
    /// Each time's path, and the index of its generic path in `uniq`.
    found: &'b mut PathMap<'k, usize>,
    uniq: &'b mut Generics,
    scratch: Vec<String>,
    /// The JSON Pointer of the value being walked.
    ptr: String,
    /// Its segments (strings past the depth kept for their capacity), and whether each is a name.
    segs: Vec<String>,
    names: Vec<bool>,
    /// The structs around it: (depth, type).
    structs: Vec<(usize, usize)>,
}

impl StripWalk<'_, '_> {
    fn value(&mut self, v: &mut Value, depth: usize) {
        match v {
            Value::Object(o) => {
                let ty = self.struct_at.get(self.ptr.as_str()).copied();
                if let Some(ty) = ty {
                    if let Some(m) = self.defaults.get(ty).filter(|m| !m.is_empty()) {
                        o.retain(|f, v| !m.iter().any(|(name, def)| *name == f.as_str() && *def == v));
                    }
                    self.structs.push((depth, ty));
                }
                let name = self.named.contains(self.ptr.as_str());
                for (k, c) in o.iter_mut() {
                    set_segment(&mut self.segs, depth, k);
                    self.child(c, depth, name);
                }
                if ty.is_some() {
                    self.structs.pop();
                }
            }
            Value::Array(a) => {
                let name = self.named.contains(self.ptr.as_str());
                for (i, c) in a.iter_mut().enumerate() {
                    set_index(&mut self.segs, depth, i);
                    self.child(c, depth, name);
                }
            }
            Value::Number(n) if n.is_i64() => {
                let Some(&at) = self.i64s.get(self.ptr.as_str()) else { return };
                // a time unless its field (the segment under the innermost struct) is not one
                let time = match self.structs.last() {
                    Some((d, ty)) => {
                        let field = self.segs.get(*d).map_or("", String::as_str);
                        let name = type_name(self.keys, *ty);
                        !NOT_TIMES.iter().any(|(t, f)| *t == name && *f == field)
                    }
                    None => true,
                };
                if time {
                    self.scratch.truncate(depth);
                    for (i, (s, n)) in self.segs.iter().take(depth).zip(&self.names).enumerate() {
                        set_segment(&mut self.scratch, i, if *n { s } else { "*" });
                    }
                    let g = self.uniq.index(&self.scratch);
                    self.found.insert(at, g);
                }
            }
            _ => {}
        }
    }

    /// Walk `c`, the child at `segs[depth]`; `name` says whether that segment is a name.
    fn child(&mut self, c: &mut Value, depth: usize, name: bool) {
        let len = self.ptr.len();
        self.ptr.push('/');
        match self.segs.get(depth) {
            Some(s) if s.contains(['~', '/']) => self.ptr.push_str(&s.replace('~', "~0").replace('/', "~1")),
            Some(s) => self.ptr.push_str(s),
            None => {}
        }
        self.names.truncate(depth);
        self.names.push(name);
        self.value(c, depth + 1);
        self.ptr.truncate(len);
    }
}

/// `path` with every segment that is data (a list index, a map key) as `*`. A segment is a name
/// when the path before it (as written, escaped) is in `named`.
fn generic(path: &str, named: &PathSet) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    for seg in path.split('/').skip(1) {
        out.push(if named.contains(&path[..at]) { unescape(seg) } else { "*".to_string() });
        at += 1 + seg.len();
    }
    out
}

/// One JSON Pointer segment, unescaped (RFC 6901).
fn unescape(seg: &str) -> String {
    if seg.contains('~') { seg.replace("~1", "/").replace("~0", "~") } else { seg.to_string() }
}

fn number_paths(v: &Value, path: &mut String, f: &mut dyn FnMut(&str)) {
    match v {
        Value::Number(_) => f(path),
        Value::Object(o) => {
            for (k, c) in o {
                let len = path.len();
                path.push('/');
                path.push_str(&k.replace('~', "~0").replace('/', "~1"));
                number_paths(c, path, f);
                path.truncate(len);
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter().enumerate() {
                let len = path.len();
                path.push('/');
                path.push_str(&i.to_string());
                number_paths(c, path, f);
                path.truncate(len);
            }
        }
        _ => {}
    }
}

/// The standard effects of each kind: `Video` and `Audio`, each with the effects a clip starts with.
fn standard_kinds() -> [(&'static str, Vec<Value>); 2] {
    [
        ("Video", filmcraft_project::effect::intrinsic_video().iter().filter_map(|e| serde_json::to_value(e).ok()).collect()),
        ("Audio", filmcraft_project::effect::intrinsic_audio().iter().filter_map(|e| serde_json::to_value(e).ok()).collect()),
    ]
}

/// What one clip's effects come to for one kind, decided on the film as given (leaving fields out
/// moves nothing in a list, so the indices hold after): with `starts` (its written list is as long
/// as the given one and starts with the standard effects) and without. `None`: written as given.
struct ClipPlan {
    len: usize,
    starts_given: bool,
    if_starts: Option<Vec<usize>>,
    if_not: Option<Vec<usize>>,
}

/// A [`ClipPlan`] per clip path and kind (the order of [`standard_kinds`]).
type Plans<'k> = PathMap<'k, [ClipPlan; 2]>;

fn plan_standard_effects<'k>(given: &Value, rec: &'k LeanRec, keys: &[String]) -> Plans<'k> {
    let kinds = standard_kinds();
    let mut plans = Plans::default();
    for (path, ty) in &rec.structs {
        if type_name(keys, *ty) != CLIP {
            continue;
        }
        let list: &[Value] = given.pointer(path).and_then(|c| c.get("effects")).and_then(Value::as_array).map_or(&[], Vec::as_slice);
        let plan = |defaults: &Vec<Value>| {
            let ids: Vec<&Value> = defaults.iter().filter_map(|d| d.get("effect")).collect();
            let starts_given = list.len() >= ids.len() && list.iter().zip(&ids).all(|(e, id)| e.get("effect") == Some(*id));
            // the reader's rule, run here on the film as given: what it would make of what is kept
            let outcome = |starts: bool| {
                let keep: Vec<usize> = (0..list.len()).filter(|i| !starts || defaults.get(*i) != list.get(*i)).collect();
                let mut back: Vec<&Value> = keep.iter().filter_map(|i| list.get(*i)).collect();
                for (i, d) in defaults.iter().enumerate() {
                    if back.get(i).and_then(|e| e.get("effect")) != d.get("effect") {
                        back.insert(i.min(back.len()), d);
                    }
                }
                (back.len() == list.len() && back.iter().zip(list).all(|(a, b)| *a == b)).then_some(keep)
            };
            ClipPlan { len: list.len(), starts_given, if_starts: if starts_given { outcome(true) } else { None }, if_not: outcome(false) }
        };
        plans.insert(path.as_str(), [plan(&kinds[0].1), plan(&kinds[1].1)]);
    }
    plans
}

/// Take each clip's standard effects at their defaults out of its `effects`; returns the header's
/// `standard_effects` (which objects are clips of which kind, and the defaults) and the clips whose
/// effects must be read as written. `plans` were made on the film as given, before its defaults
/// were left out of `project`.
fn strip_standard_effects(project: &mut Value, plans: &Plans, rec: &LeanRec, keys: &[String]) -> Result<(Value, Vec<String>), String> {
    let named: PathSet = rec.named_keys.iter().map(String::as_str).collect();
    let kinds = standard_kinds();
    let clip_paths: Vec<&str> = rec.structs.iter().filter(|(_, t)| type_name(keys, *t) == CLIP).map(|(p, _)| p.as_str()).collect();
    // each kind's clips, and the endings that could name them
    let mine: Vec<Vec<&str>> = kinds
        .iter()
        .map(|(kind, defaults)| {
            if defaults.is_empty() {
                return Vec::new();
            }
            clip_paths.iter().copied().filter(|p| track_kind(project, p).as_deref() == Some(*kind)).collect()
        })
        .collect();
    let yes: Vec<Vec<Vec<String>>> = mine.iter().map(|m| first_each(m.iter().map(|p| generic(p, &named)))).collect();
    // an ending is blocked for a kind when it names an object of the film that is not one of its clips
    let blocked = blocked_endings(project, &mine, &yes);
    let mut out = Map::new();
    let mut as_written = Vec::new();
    for (k, (kind, defaults)) in kinds.iter().enumerate() {
        let (Some(mine), Some(yes), Some(blocked)) = (mine.get(k), yes.get(k), blocked.get(k)) else { continue };
        if mine.is_empty() {
            continue;
        }
        let clips = endings_by(yes, |p| blocked.contains(p));
        for p in mine {
            let Some(plan) = plans.get(p).and_then(|ps| ps.get(k)) else { continue };
            let Some(Value::Object(clip)) = project.pointer_mut(p) else { continue };
            let written_len = clip.get("effects").and_then(Value::as_array).map_or(0, Vec::len);
            let starts = written_len == plan.len && plan.starts_given;
            match if starts { &plan.if_starts } else { &plan.if_not } {
                Some(keep) => {
                    let written = match clip.get_mut("effects") {
                        Some(Value::Array(a)) => std::mem::take(a),
                        _ => Vec::new(),
                    };
                    let mut keep = keep.iter().copied().peekable();
                    let lean: Vec<Value> = written.into_iter().enumerate().filter_map(|(i, e)| keep.next_if_eq(&i).is_some().then_some(e)).collect();
                    clip.insert("effects".into(), Value::Array(lean));
                }
                None => as_written.push(p.to_string()),
            }
        }
        out.insert(kind.to_lowercase(), json!({"clips": clips.iter().map(Pattern::text).collect::<Vec<_>>(), "effects": defaults}));
    }
    Ok((Value::Object(out), as_written))
}

/// For each kind: the endings of its clips' paths (`yes`) that also name an object of `project`
/// that is not one of its clips (`mine`). One walk over the film, whatever its size.
fn blocked_endings(project: &Value, mine: &[Vec<&str>], yes: &[Vec<Vec<String>>]) -> Vec<HashSet<Pattern>> {
    let cands: Vec<Vec<Pattern>> = yes.iter().map(|ys| first_each(ys.iter().flat_map(|g| candidates(g)))).collect();
    let mine: Vec<PathSet> = mine.iter().map(|m| m.iter().copied().collect()).collect();
    let mut hit: Vec<Vec<bool>> = cands.iter().map(|cs| vec![false; cs.len()]).collect();
    let mut open = cands.iter().map(Vec::len).sum::<usize>();
    let mut segs: Vec<String> = Vec::new();
    let mut ptr = String::new();
    fn walk(v: &Value, depth: usize, segs: &mut Vec<String>, ptr: &mut String, f: &mut dyn FnMut(&[String], &str) -> bool) -> bool {
        let go_on = |c: &Value, depth: usize, segs: &mut Vec<String>, ptr: &mut String, f: &mut dyn FnMut(&[String], &str) -> bool| {
            let len = ptr.len();
            ptr.push('/');
            if let Some(s) = segs.get(depth - 1) {
                if s.contains(['~', '/']) {
                    ptr.push_str(&s.replace('~', "~0").replace('/', "~1"));
                } else {
                    ptr.push_str(s);
                }
            }
            let more = walk(c, depth, segs, ptr, f);
            ptr.truncate(len);
            more
        };
        match v {
            Value::Object(o) => {
                if !f(&segs[..depth], ptr) {
                    return false;
                }
                for (k, c) in o {
                    set_segment(segs, depth, k);
                    if !go_on(c, depth + 1, segs, ptr, f) {
                        return false;
                    }
                }
            }
            Value::Array(a) => {
                for (i, c) in a.iter().enumerate() {
                    set_index(segs, depth, i);
                    if !go_on(c, depth + 1, segs, ptr, f) {
                        return false;
                    }
                }
            }
            _ => {}
        }
        true
    }
    walk(project, 0, &mut segs, &mut ptr, &mut |path, ptr| {
        for ((cs, hs), m) in cands.iter().zip(hit.iter_mut()).zip(&mine) {
            for (c, h) in cs.iter().zip(hs.iter_mut()) {
                if !*h && c.matches(path) && !m.contains(ptr) {
                    *h = true;
                    open -= 1;
                }
            }
        }
        open > 0
    });
    cands.into_iter().zip(hit).map(|(cs, hs)| cs.into_iter().zip(hs).filter_map(|(c, h)| h.then_some(c)).collect()).collect()
}

/// The `kind` of the track a clip at `clip` (`.../tracks/N/items/M`) sits on.
fn track_kind(project: &Value, clip: &str) -> Option<String> {
    let track = clip.rsplitn(3, '/').nth(2)?;
    project.pointer(track)?.get("kind")?.as_str().map(str::to_string)
}

#[cfg(test)]
#[path = "hyprcut_lean_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hyprcut_lean_reference.rs"]
mod reference;
