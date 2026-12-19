//! Tokigami: the timeline's colours in the registry (Jesper Makes fork, 17 Dec 2026).
//!
//! - `hyprcut.audioColor` gives an audio track a colour of its own from a small set ([`Swatch`]),
//!   or (`"color": null`) hands it back to its kind's colour. The colour is kept in the film, on
//!   the track's label, so it travels with the film and is one undo step. With `"kind"` in place of
//!   `"track"` it sets the colour of every track of that kind instead; that one is a preference of
//!   the person, not of the film, and the desktop app answers it (`hyprcut_tl_scheme.rs`).
//! - `hyprcut.timelineScheme` picks the timeline's colour scheme; View ▸ Timeline Colours has one
//!   item per scheme. The scheme belongs to the open window, which answers it.
//!
//! The colours themselves live in the desktop app; the engine knows only the names. One hook:
//! `commands.rs` adds [`commands`] to the list.

use filmcraft_project::{Label, TrackId};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, track_p};
use crate::{Result, Session};

/// Give an audio track a colour, or every track of a kind.
pub const AUDIO_COLOR: &str = "hyprcut.audioColor";
/// Pick the timeline's colour scheme.
pub const SCHEME: &str = "hyprcut.timelineScheme";
/// The menu items, one per scheme: `hyprcut.timelineScheme.<key>`.
pub const SCHEME_ITEMS: [(&str, &str); 4] = [
    ("hyprcut.timelineScheme.slate", "Slate"),
    ("hyprcut.timelineScheme.graphite", "Graphite"),
    ("hyprcut.timelineScheme.ink", "Ink"),
    ("hyprcut.timelineScheme.contrast", "High Contrast"),
];

/// The colours an audio clip can have. Each scheme draws them in its own shade; the names stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Swatch {
    Teal,
    Steel,
    Sage,
    Sand,
    Rose,
    Lavender,
    Ice,
    Slate,
}

impl Swatch {
    pub const ALL: [Swatch; 8] = [Swatch::Teal, Swatch::Steel, Swatch::Sage, Swatch::Sand, Swatch::Rose, Swatch::Lavender, Swatch::Ice, Swatch::Slate];

    pub fn key(self) -> &'static str {
        match self {
            Swatch::Teal => "teal",
            Swatch::Steel => "steel",
            Swatch::Sage => "sage",
            Swatch::Sand => "sand",
            Swatch::Rose => "rose",
            Swatch::Lavender => "lavender",
            Swatch::Ice => "ice",
            Swatch::Slate => "slate",
        }
    }

    pub fn parse(s: &str) -> Option<Swatch> {
        let s = s.trim().to_lowercase();
        Swatch::ALL.into_iter().find(|w| w.key() == s)
    }

    /// The track label that keeps this colour in the film.
    pub fn label(self) -> Label {
        match self {
            Swatch::Teal => Label::Teal,
            Swatch::Steel => Label::Blue,
            Swatch::Sage => Label::Green,
            Swatch::Sand => Label::Yellow,
            Swatch::Rose => Label::Rose,
            Swatch::Lavender => Label::Lavender,
            Swatch::Ice => Label::Caribbean,
            Swatch::Slate => Label::Iris,
        }
    }

    /// The colour a track label shows as: ours for the labels we write, the nearest for the rest
    /// (a film imported from another editor brings its own).
    pub fn of_label(l: Label) -> Swatch {
        match l {
            Label::Teal | Label::Forest => Swatch::Teal,
            Label::Blue | Label::Cerulean => Swatch::Steel,
            Label::Green => Swatch::Sage,
            Label::Yellow | Label::Mango | Label::Tan | Label::Brown => Swatch::Sand,
            Label::Rose | Label::Magenta => Swatch::Rose,
            Label::Lavender | Label::Violet | Label::Purple => Swatch::Lavender,
            Label::Caribbean => Swatch::Ice,
            Label::Iris => Swatch::Slate,
        }
    }
}

/// The kinds of sound a track can carry, each with a colour of its own.
pub const KINDS: [&str; 4] = ["camera", "voice", "music", "effects"];

pub(crate) fn commands() -> Vec<CommandSpec> {
    let mut v = vec![
        CommandSpec {
            id: AUDIO_COLOR,
            label: "Audio Colour",
            menu: &[],
            shortcut: None,
            params: r#"{"track":id|"A1","color":"teal"|"steel"|"sage"|"sand"|"rose"|"lavender"|"ice"|"slate"|null} or {"kind":"camera"|"voice"|"music"|"effects","color":...|null}"#,
            enabled: always,
            run: audio_color,
            journal: true,
            named: crate::commands::NamedKeys::NONE,
        },
        CommandSpec {
            id: SCHEME,
            label: "Timeline Colours",
            menu: &[],
            shortcut: None,
            params: r#"{"scheme":"slate"|"graphite"|"ink"|"contrast"?}  (says which is in use when left out)"#,
            enabled: always,
            run: headless,
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
    ];
    v.extend(SCHEME_ITEMS.iter().map(|(id, label)| CommandSpec {
        id,
        label,
        menu: &["View", "Timeline Colours"],
        shortcut: None,
        params: "{}",
        enabled: always,
        run: headless,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }));
    v
}

fn headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(SCHEME, "the timeline's colours belong to the open window; there is none here"))
}

/// `hyprcut.audioColor` for a track: kept on the track's label, one undo step.
fn audio_color(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("kind").is_some() {
        return Err(bad(AUDIO_COLOR, "a kind's colour belongs to the open window; give `track` here"));
    }
    let swatch = match p.get("color") {
        None => return Err(bad(AUDIO_COLOR, "give `color`: a colour name, or null for the kind's colour")),
        Some(Value::Null) => None,
        Some(v) => {
            Some(v.as_str().and_then(Swatch::parse).ok_or_else(|| bad(AUDIO_COLOR, format!("no colour {v}: {}", Swatch::ALL.map(Swatch::key).join(", "))))?)
        }
    };
    let id: TrackId = track_p(s, p, "track", AUDIO_COLOR)?.ok_or_else(|| bad(AUDIO_COLOR, "give `track`: its id or its name (A1)"))?;
    let seq = s.active_sequence().ok_or(crate::EngineError::NoSequence)?;
    let Some(at) = seq.audio_tracks.iter().position(|t| t.id == id) else {
        return Err(bad(AUDIO_COLOR, "only audio tracks take an audio colour"));
    };
    let label = swatch.map(Swatch::label);
    if seq.audio_tracks[at].label == label {
        return Ok(json!({"track": format!("A{}", at + 1), "color": swatch.map(Swatch::key), "changed": false}));
    }
    s.edit_sequence("Audio Colour", move |q, _, _| {
        if let Some(t) = q.audio_tracks.iter_mut().find(|t| t.id == id) {
            t.label = label;
        }
        Ok(())
    })?;
    Ok(json!({"track": format!("A{}", at + 1), "color": swatch.map(Swatch::key), "changed": true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A colour kept on a track reads back as the same colour, so a saved film opens as it was.
    #[test]
    fn every_colour_survives_its_label() {
        for w in Swatch::ALL {
            assert_eq!(Swatch::of_label(w.label()), w);
        }
        let labels: std::collections::HashSet<_> = Swatch::ALL.map(Swatch::label).into_iter().collect();
        assert_eq!(labels.len(), Swatch::ALL.len());
    }

    /// The colour goes on the track in one undo step, and undo takes it off again.
    #[test]
    fn a_track_colour_is_one_undo_step() {
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"name": "Test"})).unwrap();
        let a1 = |s: &Session| s.active_sequence().unwrap().audio_tracks[0].label;
        assert_eq!(a1(&s), None);
        s.execute(AUDIO_COLOR, json!({"track": "A1", "color": "rose"})).unwrap();
        assert_eq!(a1(&s), Some(Swatch::Rose.label()));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(a1(&s), None);
        assert!(s.execute(AUDIO_COLOR, json!({"track": "A1", "color": "brown"})).is_err());
        assert!(s.execute(AUDIO_COLOR, json!({"track": "V1", "color": "teal"})).is_err());
    }
}
