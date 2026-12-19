//! AG-08: the note view stays inside its bound on a 2,000-clip film, shows what is under the note,
//! and refuses a note that changed.

use std::time::Instant;

use serde_json::json;

use crate::hyprcut_sheet::diff::tests::big_film;

fn note_anchor(s: &mut crate::Session, n: usize) -> String {
    let list = s.execute("hyprcut.note.list", json!({})).unwrap();
    let text = list.to_string();
    let notes = list["notes"].as_array().unwrap_or_else(|| panic!("{text}"));
    notes[n]["anchor"].as_str().unwrap().to_string()
}

#[test]
fn the_note_view_stays_within_its_bound_on_the_2000_clip_film() {
    let mut s = big_film(40);
    let anchor = note_anchor(&mut s, 10); // at 525 s
    for (window, lines, bytes) in [(10.0, 60, 6000), (300.0, 60, 6000), (300.0, 20, 2000), (5.0, 200, 50_000)] {
        let t = Instant::now();
        let v = s.execute("hyprcut.sheet.note", json!({"note": anchor, "window": window, "maxLines": lines, "maxBytes": bytes})).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let text = v["view"].as_str().unwrap();
        eprintln!(
            "note view, window {window} s, bound {lines} lines {bytes} B: {ms:.1} ms, {} lines, {} B, {} clips of {} in the window",
            text.lines().count(),
            text.len(),
            v["clips"],
            v["inWindow"]
        );
        assert!(text.lines().count() <= lines, "over {lines} lines:\n{text}");
        assert!(text.len() <= bytes, "over {bytes} bytes:\n{text}");
        assert!(text.contains(&anchor), "{text}");
        // the shot under the note (525 s is in shot 262) and its sound, with handles and the link
        assert!(text.contains("\"shot 262\""), "{text}");
        assert!(text.contains("# handles") && text.contains("linked"), "{text}");
        // nothing far away
        assert!(!text.contains("\"shot 0\"") && !text.contains("\"shot 999\""), "{text}");
        if v["inWindow"].as_u64() > v["clips"].as_u64() {
            assert!(text.contains("# left out:"), "{text}");
        }
    }
}

#[test]
fn a_changed_note_is_refused_and_the_playhead_works_without_one() {
    let mut s = big_film(2);
    let anchor = note_anchor(&mut s, 0);
    s.execute("hyprcut.note.edit", json!({"note": anchor, "text": "changed words"})).unwrap();
    let e = s.execute("hyprcut.sheet.note", json!({"note": anchor})).unwrap_err().to_string();
    assert!(e.contains("changed"), "{e}");
    let v = s.execute("hyprcut.sheet.note", json!({"seconds": 101.0, "window": 3.0})).unwrap();
    assert!(v["view"].as_str().unwrap().contains("\"shot 50\""), "{v}");
}
