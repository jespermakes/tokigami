//! AG-08: the footage sheet's keys go on from the cut sheet's, insert takes one, the edit answer
//! carries the new keys, and the cut sheet shows what each clip says.

use filmcraft_media::DemoScene;
use serde_json::json;

use crate::Session;
use crate::media_test_util::{make_movie, session_with, tmp_dir};

fn sheet(s: &mut Session) -> String {
    s.execute("hyprcut.sheet", json!({})).unwrap()["sheet"].as_str().unwrap().to_string()
}

fn clip_count(s: &Session) -> usize {
    s.active_sequence().unwrap().all_tracks().map(|t| t.items.len()).sum()
}

#[test]
fn footage_keys_follow_the_cut_sheet_and_insert_takes_one() {
    let root = tmp_dir("sheet-footage");
    let (a, b) = (root.join("a.mov"), root.join("b.mov"));
    make_movie(&a, DemoScene::Aurora, 160, 90, 24);
    make_movie(&b, DemoScene::CityNight, 160, 90, 24);
    let (mut s, _, _) = session_with(&[&a]);
    s.execute("file.import", json!({"paths": [b.to_string_lossy()]})).unwrap();

    let f = s.execute("hyprcut.sheet.footage", json!({})).unwrap();
    let text = f["footage"].as_str().unwrap();
    assert_eq!(f["first"], 2, "the cut sheet has f1");
    assert!(text.contains("f2") && text.contains("b.mov") && !text.contains("a.mov"), "{text}");

    let n = clip_count(&s);
    let r = s.execute("hyprcut.sheet.edit", json!({"edits": "insert f2 0.0 0.5 at 0.0 track V1"})).unwrap();
    assert!(clip_count(&s) > n, "b's range came in");
    // b now plays first, so the keys shifted: the answer says the new ones
    let files = r["files"].as_object().unwrap_or_else(|| panic!("no files in {r}"));
    assert!(files.values().any(|v| v.as_str().unwrap().ends_with("b.mov")), "{r}");
    let after = s.execute("hyprcut.sheet.footage", json!({})).unwrap();
    assert_eq!(after["files"], 0, "nothing is left off the timeline");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_cut_sheet_shows_what_each_clip_says_and_still_applies_unchanged() {
    let root = tmp_dir("sheet-words");
    let a = root.join("a.mov");
    make_movie(&a, DemoScene::Aurora, 160, 90, 24);
    let (mut s, items, _) = session_with(&[&a]);
    let t = json!({"language": "en", "words": [
        {"text": "the", "start": 0, "end": 1000},
        {"text": "door", "start": 1000, "end": 2000},
    ]});
    s.execute("transcript.set", json!({"item": items[0].0, "transcript": t})).unwrap();
    let text = sheet(&mut s);
    assert!(text.contains("# says: the door"), "{text}");
    assert_eq!(s.execute("hyprcut.sheet.apply", json!({"sheet": text})).unwrap()["applied"], 0);
    let lean = s.execute("hyprcut.sheet", json!({"words": false})).unwrap()["sheet"].as_str().unwrap().to_string();
    assert!(!lean.contains("says:"));
    let _ = std::fs::remove_dir_all(root);
}
