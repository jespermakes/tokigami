// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The lean writer as it was before it was made fast (AF-9 as shipped in `95180952c`), kept for
//! tests only: the fast writer must give the same bytes (our design notes on the lean writer, 18 Dec 2026).
//! Only [`learn`] (shared, it holds the defaults learnt in this process) now hands back the typed
//! film, which this copy turns into JSON as before.

use super::{
    AS_WRITTEN, CLIP, FORMAT, NOT_TIMES, Pattern, VERSION, any_match, defaults, learn, number_paths, pointer, seconds_to_ticks, segments, ticks_to_seconds,
    track_kind, type_name,
};
use crate::hyprcut_schema_trace::LeanRec;
use filmcraft_project::Project;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The shortest path endings that match every path in `yes` and none in `no`. `yes` paths are
/// generic (`*` where a segment is data), `no` paths concrete.
fn endings(yes: &[Vec<String>], no: &[Vec<String>]) -> Vec<Pattern> {
    let mut out: BTreeSet<Pattern> = BTreeSet::new();
    for g in yes {
        if any_match(&out.iter().cloned().collect::<Vec<_>>(), g) {
            continue;
        }
        let pick = (1..=g.len())
            .map(|k| Pattern { anchored: k == g.len(), segs: g[g.len() - k..].to_vec() })
            .find(|p| !no.iter().any(|n| p.matches(n)))
            .unwrap_or(Pattern { anchored: true, segs: g.clone() });
        out.insert(pick);
    }
    out.into_iter().collect()
}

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
    let key_text = |k: &Key| -> String {
        match k {
            Key::None => String::new(),
            Key::At(a, b) => text[*a..*b].to_string(),
            Key::Owned(s) => s.clone(),
        }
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
                let path: Vec<String> = stack
                    .iter()
                    .map(|fr| match fr {
                        Frame::Object(k) => key_text(k),
                        Frame::Array(index) => index.to_string(),
                    })
                    .collect();
                if path.first().map(String::as_str) == Some("project") && any_match(patterns, &path[1..]) {
                    let num = &text[start..i];
                    let new = f(num).ok_or_else(|| format!("`{num}` at {} is not a time", pointer(&path)))?;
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

/// A lean film as FilmCraft's envelope (compact JSON).
fn expand(bytes: &[u8]) -> Result<Vec<u8>, String> {
    /// The header alone: the project is skipped over, not built.
    #[derive(serde::Deserialize)]
    struct Header {
        version: Option<u64>,
        #[serde(default)]
        seconds: Vec<String>,
    }
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
    let header: Header = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let version = header.version.ok_or("a Tokigami film without its `version`")?;
    if version > u64::from(VERSION) {
        return Err(format!("a Tokigami film of layout version {version}, from a newer Tokigami (this one reads up to {VERSION})"));
    }
    let seconds: Vec<Pattern> = header.seconds.iter().map(|p| Pattern::parse(p)).collect();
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
    serde_json::to_vec(&Value::Object(env)).map_err(|e| e.to_string())
}

fn restore_standard_effects(project: &mut Value, standard: &Value) -> Result<(), String> {
    let Some(kinds) = standard.as_object() else { return Ok(()) };
    for spec in kinds.values() {
        let clips: Vec<Pattern> =
            spec.get("clips").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(Pattern::parse).collect()).unwrap_or_default();
        let effects: Vec<Value> = spec.get("effects").and_then(Value::as_array).cloned().unwrap_or_default();
        if clips.is_empty() || effects.is_empty() {
            continue;
        }
        let mut path = Vec::new();
        visit_objects(project, &mut path, &mut |path, obj| {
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
fn visit_objects(v: &mut Value, path: &mut Vec<String>, f: &mut dyn FnMut(&[String], &mut Map<String, Value>)) {
    match v {
        Value::Object(o) => {
            f(path, o);
            for (k, c) in o.iter_mut() {
                path.push(k.clone());
                visit_objects(c, path, f);
                path.pop();
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter_mut().enumerate() {
                path.push(i.to_string());
                visit_objects(c, path, f);
                path.pop();
            }
        }
        _ => {}
    }
}

/// A lean film from the stock encoder's compact bytes, laid out for reading. Refused (`Err`) when
/// it does not read back as the same film.
pub(super) fn write(compact: &[u8]) -> Result<Vec<u8>, String> {
    let original: Value = serde_json::from_slice(compact).map_err(|e| e.to_string())?;
    let Some(env) = original.as_object() else { return Err("not a film".into()) };
    if env.get("format").and_then(Value::as_str) != Some(crate::FORMAT_ID) {
        return Err("not a FilmCraft envelope".into());
    }
    let given = env.get("project").ok_or("no project")?;
    let mut project = given.clone();

    // 1. fields at their defaults, out (one walk as the types read the film gives every path)
    let (want, rec, keys) = learn(&project)?;
    let want = serde_json::to_value(&want).map_err(|e| e.to_string())?;
    {
        let d = defaults().lock().map_err(|_| "defaults poisoned")?;
        for (path, ty) in &rec.structs {
            let Some(m) = keys.get(*ty).and_then(|k| d.get(k)) else { continue };
            let Some(Value::Object(o)) = project.pointer_mut(path) else { continue };
            o.retain(|f, v| !matches!(m.get(f.as_str()), Some(Some(def)) if def == v));
        }
    }

    // 2. times: the paths of every tick still written, as path endings
    let named: HashSet<&str> = rec.named_keys.iter().map(String::as_str).collect();
    let struct_at: HashMap<&str, usize> = rec.structs.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    let mut times: Vec<Vec<String>> = Vec::new();
    let mut time_paths: HashSet<String> = HashSet::new();
    for p in &rec.i64s {
        if !project.pointer(p).is_some_and(Value::is_i64) || !is_time(p, &struct_at, &keys) {
            continue;
        }
        times.push(generic(p, &named));
        time_paths.insert(p.clone());
    }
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
    let (standard, as_written) = strip_standard_effects(&mut project, given, &rec, &keys)?;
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
    let back: craft_fcproj_format::EnvelopeIn<Project> = serde_json::from_slice(&expand(&lean)?).map_err(|e| format!("does not read back: {e}"))?;
    let same = serde_json::to_value(&back.project).ok().as_ref() == Some(&want)
        && back.generator.as_deref() == env.get("generator").and_then(Value::as_str)
        && back.view.as_ref() == env.get("view").filter(|v| !v.is_null());
    if !same {
        return Err("does not read back as the same film".into());
    }
    Ok(lean)
}

/// `path` with every segment that is data (a list index, a map key) as `*`.
fn generic(path: &str, named: &HashSet<&str>) -> Vec<String> {
    let segs = segments(path);
    let mut parent = String::new();
    let mut out = Vec::with_capacity(segs.len());
    for s in &segs {
        out.push(if named.contains(parent.as_str()) { s.clone() } else { "*".to_string() });
        parent.push('/');
        parent.push_str(&s.replace('~', "~0").replace('/', "~1"));
    }
    out
}

/// Take each clip's standard effects at their defaults out of its `effects`; returns the header's
/// `standard_effects` (which objects are clips of which kind, and the defaults) and the clips whose
/// effects must be read as written.
/// `given` is the film as given (before its defaults were left out of `project`): clips are compared
/// with the standard effects there, list for list (leaving fields out moves nothing in a list).
fn strip_standard_effects(project: &mut Value, given: &Value, rec: &LeanRec, keys: &[String]) -> Result<(Value, Vec<String>), String> {
    let named: HashSet<&str> = rec.named_keys.iter().map(String::as_str).collect();
    let kinds: [(&str, Vec<Value>); 2] = [
        ("Video", filmcraft_project::effect::intrinsic_video().iter().filter_map(|e| serde_json::to_value(e).ok()).collect()),
        ("Audio", filmcraft_project::effect::intrinsic_audio().iter().filter_map(|e| serde_json::to_value(e).ok()).collect()),
    ];
    let clip_paths: Vec<&str> = rec.structs.iter().filter(|(_, t)| type_name(keys, *t) == CLIP).map(|(p, _)| p.as_str()).collect();
    let mut every_object: Vec<Vec<String>> = Vec::new();
    let mut path = Vec::new();
    let mut probe = project.clone();
    visit_objects(&mut probe, &mut path, &mut |p, _| every_object.push(p.to_vec()));
    let mut out = Map::new();
    let mut as_written = Vec::new();
    for (kind, defaults) in &kinds {
        if defaults.is_empty() {
            continue;
        }
        let ids: Vec<&Value> = defaults.iter().filter_map(|d| d.get("effect")).collect();
        let mine: Vec<&str> = clip_paths.iter().copied().filter(|p| track_kind(project, p).as_deref() == Some(*kind)).collect();
        if mine.is_empty() {
            continue;
        }
        let mine_set: HashSet<Vec<String>> = mine.iter().map(|p| segments(p)).collect();
        let yes: Vec<Vec<String>> = mine.iter().map(|p| generic(p, &named)).collect();
        let no: Vec<Vec<String>> = every_object.iter().filter(|o| !mine_set.contains(*o)).cloned().collect();
        let clips = endings(&yes, &no);
        for p in &mine {
            let list: Vec<Value> = given.pointer(p).and_then(|c| c.get("effects")).and_then(Value::as_array).cloned().unwrap_or_default();
            let Some(Value::Object(clip)) = project.pointer_mut(p) else { continue };
            let written: Vec<Value> = clip.get("effects").and_then(Value::as_array).cloned().unwrap_or_default();
            let starts = written.len() == list.len() && list.len() >= ids.len() && list.iter().zip(&ids).all(|(e, id)| e.get("effect") == Some(*id));
            let keep: Vec<usize> = (0..list.len()).filter(|i| !starts || defaults.get(*i) != list.get(*i)).collect();
            let lean: Vec<Value> = keep.iter().filter_map(|i| written.get(*i).cloned()).collect();
            // the reader's rule, run here on the film as given: what it would make of what is kept
            let mut back: Vec<Value> = keep.iter().filter_map(|i| list.get(*i).cloned()).collect();
            for (i, d) in defaults.iter().enumerate() {
                if back.get(i).and_then(|e| e.get("effect")) != d.get("effect") {
                    back.insert(i.min(back.len()), d.clone());
                }
            }
            if back == list {
                clip.insert("effects".into(), Value::Array(lean));
            } else {
                as_written.push(p.to_string());
            }
        }
        out.insert(kind.to_lowercase(), json!({"clips": clips.iter().map(Pattern::text).collect::<Vec<_>>(), "effects": defaults}));
    }
    Ok((Value::Object(out), as_written))
}

/// Whether the `i64` at `path` is a time: its field is not one of [`NOT_TIMES`].
fn is_time(path: &str, struct_at: &HashMap<&str, usize>, keys: &[String]) -> bool {
    let mut cut = path.len();
    while let Some(i) = path[..cut].rfind('/') {
        if let Some(ty) = struct_at.get(&path[..i]) {
            let field = path[i + 1..].split('/').next().unwrap_or("");
            let name = type_name(keys, *ty);
            return !NOT_TIMES.iter().any(|(t, f)| *t == name && *f == field);
        }
        cut = i;
    }
    true
}
