// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork: the export guard for privacy blurs that did not convert.
//!
//! A film converted from roughcut marks each tracked blur it could not bring over with a marker
//! named `BLUR NOT CONVERTED`. While such a marker is in a sequence, an export of it shows faces
//! and lettering that were meant to be hidden. The guard warns; it never blocks.
//!
//! This file uses only the engine, so `filmcraft-cli` includes it too (`#[path]`, it has no
//! dependency on the UI crate): the app's control port and the headless CLI answer an export with
//! the same warning. The export page's banner is in `hyprcut_export.rs`.

use filmcraft_engine::Session;
use filmcraft_project::{ItemId, Sequence};
use serde_json::{Value, json};

/// What the converter (`tools/bench/rc2cut.py`) names the marker of a blur it left out.
pub const MARKER: &str = "BLUR NOT CONVERTED";

/// The commands that write picture out of the house's reach, whose result carries the warning.
const EXPORTS: [&str; 4] = ["file.exportMedia", "export.quick", "export.queue.add", "file.exportFrame"];

/// How many blurs of `seq` did not convert: its markers whose name starts with [`MARKER`].
pub fn missing_blurs(seq: &Sequence) -> usize {
    seq.markers.iter().filter(|m| m.name.starts_with(MARKER)).count()
}

/// The warning for `n` missing blurs, in English (the page translates its own copy).
pub fn warning(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 privacy blur is missing in this film (marker \"{MARKER}\"). This export must not leave the house.")),
        n => Some(format!("{n} privacy blurs are missing in this film (markers \"{MARKER}\"). This export must not leave the house.")),
    }
}

/// Whether the fork's behaviour is on where there is no app to ask (the CLI): as the app,
/// everything but `HYPRCUT_SKIN=off`.
pub fn env_on() -> bool {
    filmcraft_time::hyprcut_app::fork_on()
}

/// The result of command `id`, with the warning added when it exported a sequence (`sequence` in
/// `params`, else the active one) that still has missing blurs: `blursNotConverted` (the count),
/// `privacyWarning` (the text), and the text among the export report's `warnings` when the
/// command waited for one. Everything else comes back untouched.
pub fn annotate(on: bool, s: &Session, id: &str, params: &Value, mut out: Value) -> Value {
    if !on || !EXPORTS.contains(&id) {
        return out;
    }
    let seq = match params.get("sequence").and_then(Value::as_u64) {
        Some(q) => s.project.sequence(ItemId(q)),
        None => s.active_sequence(),
    };
    let n = seq.map_or(0, missing_blurs);
    let (Some(text), Some(object)) = (warning(n), out.as_object_mut()) else { return out };
    object.insert("blursNotConverted".into(), json!(n));
    object.insert("privacyWarning".into(), json!(text));
    if let Some(report) = object.get_mut("result").and_then(Value::as_object_mut) {
        let list = report.entry("warnings").or_insert_with(|| json!([]));
        if let Some(list) = list.as_array_mut() {
            list.push(json!(text));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(markers: &[&str]) -> Session {
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"width": 16, "height": 16})).unwrap();
        for (i, name) in markers.iter().enumerate() {
            s.execute("markers.add", json!({"target": "program", "time": (i as u64) * 254_016_000_000, "name": name})).unwrap();
        }
        s
    }

    #[test]
    fn counts_only_the_markers_of_blurs_left_out() {
        let s = film(&["BLUR NOT CONVERTED", "note", "BLUR NOT CONVERTED (lettering)", "BLUR BAKED", "FLAG blur"]);
        assert_eq!(missing_blurs(s.active_sequence().unwrap()), 2);
        assert_eq!(missing_blurs(film(&["note"]).active_sequence().unwrap()), 0);
    }

    #[test]
    fn an_export_result_carries_the_warning_and_nothing_else_does() {
        let s = film(&["BLUR NOT CONVERTED", "BLUR NOT CONVERTED"]);
        let done = json!({"job": 1, "path": "a.mp4", "result": {"encoder": "software"}});
        let out = annotate(true, &s, "file.exportMedia", &json!({}), done.clone());
        assert_eq!(out["blursNotConverted"], 2);
        let text = out["privacyWarning"].as_str().unwrap();
        assert!(text.contains("must not leave the house"));
        assert!(out["result"]["warnings"].as_array().unwrap().iter().any(|w| w == text));
        assert_eq!(out["path"], done["path"]);
        // not an export, the fork switched off, or a film with every blur in: untouched
        assert_eq!(annotate(true, &s, "timeline.razor", &json!({}), done.clone()), done);
        assert_eq!(annotate(false, &s, "file.exportMedia", &json!({}), done.clone()), done);
        assert_eq!(annotate(true, &film(&["BLUR BAKED"]), "file.exportMedia", &json!({}), done.clone()), done);
    }
}
