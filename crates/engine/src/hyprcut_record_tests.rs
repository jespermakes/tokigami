//! Tests of [`crate::hyprcut_record`]: the script in screen lines, the end of a reading, the take
//! check, and a whole chapter read headless into a film box.

use super::*;
use crate::voiceover::Synthetic;
use serde_json::json;

const SCRIPT: &str = "# THE CABIN, SCRIPT v7\n\nPure voiceover. A note to the reader, not read.\n\n---\n\n## COLD OPEN\n\n\
There is a small wooden building at the edge of my property. I helped build it.\n\n---\n\n\
## CHAPTER 1: Yes\n*A complete sentence, and the only quick decision.*\n\n\
It was a beautiful morning. At least that's how I remember it.\n\nMy daughter Julie came and asked me.\n";

#[test]
fn a_script_reads_as_chapters_of_lines_without_notes_rules_or_subtitles() {
    let s = parse_script(SCRIPT);
    assert_eq!(s.chapters.len(), 2);
    assert_eq!(s.chapters[0].title, "COLD OPEN");
    let all: Vec<&String> = s.chapters.iter().flat_map(|c| &c.lines).collect();
    assert!(!all.iter().any(|l| l.contains("note to the reader") || l.contains("quick decision") || l.contains("---")));
    assert!(s.chapters[1].lines.iter().any(|l| l.contains("Julie")));
}

#[test]
fn a_script_without_chapters_is_one_chapter() {
    let s = parse_script("Good evening, Jesper.\nYou asked me to explain.\n\nFirst, the problem.");
    assert_eq!(s.chapters.len(), 1);
    assert!(!s.chapters[0].lines.is_empty());
}

#[test]
fn a_long_paragraph_fits_the_screen_and_keeps_every_word() {
    let para = "There is a small wooden building at the edge of my property, and I helped build it, but I didn't design it, my daughter did that, and I paid for some of it, but I don't own it, and for about a year and a half I walked down there most days for no good reason, because the person it was built for was on the other side of the planet. So I brought a lawnmower.";
    let lines = split_paragraph(para, MAX_LINE);
    assert!(lines.len() > 1);
    assert!(lines.iter().all(|l| l.chars().count() <= MAX_LINE), "{lines:?}");
    assert_eq!(lines.join(" ").split_whitespace().collect::<Vec<_>>(), para.split_whitespace().collect::<Vec<_>>());
}

fn tone(seconds: f64, amp: f32) -> Vec<f32> {
    let n = (seconds * f64::from(RATE)) as usize;
    (0..n).map(|i| amp * (i as f32 * 2.0 * std::f32::consts::PI * 180.0 / RATE as f32).sin()).collect()
}

fn quiet(seconds: f64) -> Vec<f32> {
    // a room: a little hiss, not digital silence
    let n = (seconds * f64::from(RATE)) as usize;
    (0..n).map(|i| 0.002 * ((i * 7919 % 1000) as f32 / 500.0 - 1.0)).collect()
}

#[test]
fn a_reading_ends_after_the_quiet_that_follows_the_voice_not_before_it() {
    let room = quiet(2.0);
    let mut ep = Endpoint::new(RATE, threshold_from_room(&room, RATE));
    assert!(!ep.feed(&quiet(3.0)), "quiet before the voice never ends a take");
    assert!(!ep.feed(&tone(2.0, 0.3)));
    assert!(!ep.feed(&quiet(0.6)), "a breath is not the end");
    assert!(!ep.feed(&tone(1.0, 0.3)));
    assert!(ep.feed(&quiet(END_QUIET_S + 0.2)));
    assert!(ep.first_voice < ep.last_voice);
}

#[test]
fn the_check_finds_clipping_quiet_and_a_cut_short_reading() {
    let line = "The new rafters are cut from the same spruce we milled in the spring, so the cabin is still standing on its own trees.";
    let mut hot = tone(5.0, 0.3);
    for k in 0..5 {
        hot[RATE as usize * 3 + k * 1000] = 1.0;
    }
    match check_take(&hot, RATE, line, Some((0.0, 5.0)), 5.0) {
        Verdict::Clipped { word, .. } => assert!(line.contains(&word) && !word.is_empty()),
        v => panic!("not clipped: {v:?}"),
    }
    assert_eq!(check_take(&tone(5.0, 0.01), RATE, line, Some((0.0, 5.0)), 5.0), Verdict::Quiet);
    assert_eq!(check_take(&tone(1.0, 0.3), RATE, line, Some((0.0, 1.0)), 1.0), Verdict::Short);
    assert!(check_take(&tone(5.0, 0.3), RATE, line, Some((0.0, 5.0)), 5.0).good());
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tokigami-record-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("5-notes")).unwrap();
    d
}

/// Pumps until `done` holds (at most 400 passes of 0.1 s).
fn pump_until(s: &mut Session, done: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..400 {
        let st = s.execute("record.pump", json!({"frames": RATE / 10})).unwrap();
        if done(&st) {
            return st;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("never got there: {}", s.execute("record.state", json!({})).unwrap());
}

/// Room, then each reading as voice followed by quiet.
fn readings(r: &[f64]) -> Vec<f32> {
    let mut v = quiet(COUNT_IN_S + 0.5);
    for secs in r {
        v.extend(tone(*secs, 0.3));
        v.extend(quiet(END_QUIET_S + 0.6));
    }
    v
}

#[test]
fn a_chapter_read_twice_lands_one_file_per_take_and_resumes_where_it_stopped() {
    let dir = tmp("chapter");
    std::fs::write(dir.join("5-notes").join("cabin_SCRIPT_v7.md"), SCRIPT).unwrap();
    std::fs::write(dir.join("5-notes").join("cabin script v6 fixes.md"), "## not this one\n\nNo.").unwrap();
    let mut s = Session::default();
    // chapter 1 (cold open) is one line: two readings, the second cut short and read again
    s.voiceover.input = Some(Box::new(SyntheticInput::new(Synthetic::Buffer(vec![readings(&[5.0, 0.8, 5.0])]))));
    s.execute("record.open", json!({"box": dir.to_string_lossy()})).unwrap();
    let st = pump_until(&mut s, |st| st["phase"] == "ready");
    assert!(st["scriptPath"].as_str().unwrap().contains("SCRIPT_v7"), "the script, not the notes about it");
    assert_eq!(st["chapter"], 1);
    s.execute("record.start", json!({})).unwrap();
    pump_until(&mut s, |st| st["phase"] == "take");
    pump_until(&mut s, |st| st["cue"]["cue"] == "onceMore");
    let st = pump_until(&mut s, |st| st["cue"]["cue"] == "again");
    assert!(st["cue"]["why"].as_str().unwrap().contains("short"));
    let st = pump_until(&mut s, |st| st["phase"] == "chapterDone" && st["pendingWrites"] == 0);
    assert_eq!(st["chapterTakes"], 3);
    assert_eq!(st["chapterAsked"], 1);
    let wavs: Vec<_> = std::fs::read_dir(dir.join("2-sound/vo/raw/ch01")).unwrap().flatten().collect();
    assert_eq!(wavs.len(), 3, "one file per take");
    let log = std::fs::read_to_string(dir.join("2-sound/vo/raw/takes.jsonl")).unwrap();
    assert_eq!(log.lines().count(), 3);

    // a new session on the same box starts at the chapter not yet read
    let mut again = Session::default();
    again.execute("record.open", json!({"box": dir.to_string_lossy()})).unwrap();
    let st = pump_until(&mut again, |st| st["phase"] == "ready");
    assert_eq!(st["chapter"], 2);
    assert_eq!(st["chapters"][0]["done"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_kept_take_counts_as_good_after_a_restart() {
    let t = |take, verdict: &str| TakeRecord {
        chapter: 0,
        line: 0,
        take,
        text: String::new(),
        verdict: verdict.into(),
        kept: false,
        file: String::new(),
        seconds: 1.0,
    };
    let folded = fold_kept(vec![t(1, "good"), t(2, "clipped"), t(2, "kept")]);
    assert_eq!(folded.len(), 2);
    assert!(folded.iter().any(|x| x.take == 2 && x.kept));
}

#[test]
fn the_box_is_above_the_films_own_folder() {
    assert_eq!(film_box("/mnt/media/projects/2026-11-shed/hyprcut/shed.fcproj").unwrap(), PathBuf::from("/mnt/media/projects/2026-11-shed"));
    assert_eq!(film_box("/mnt/media/projects/x/cut.fcproj").unwrap(), PathBuf::from("/mnt/media/projects/x"));
}

/// A box whose chapter 2 (two lines) already has takes on the drive: line 1 two good ones (1 s and
/// 2 s), line 2 a good one (1.5 s) and a clipped one after it.
fn box_with_takes(name: &str) -> PathBuf {
    let dir = tmp(name);
    std::fs::write(dir.join("5-notes").join("cabin_SCRIPT_v7.md"), SCRIPT).unwrap();
    let raw = dir.join("2-sound/vo/raw");
    std::fs::create_dir_all(raw.join("ch02")).unwrap();
    let mut log = String::new();
    for (line, take, secs, verdict) in [(0, 1, 1.0, "good"), (0, 2, 2.0, "good"), (1, 1, 1.5, "good"), (1, 2, 1.0, "clipped")] {
        let f = raw.join(format!("ch02/ch02-l{:03}-t{take}.wav", line + 1));
        std::fs::write(&f, crate::voiceover::write_wav_f32(&tone(secs, 0.3), RATE)).unwrap();
        let rec = TakeRecord {
            chapter: 1,
            line,
            take,
            text: format!("line {}", line + 1),
            verdict: verdict.into(),
            kept: false,
            file: f.to_string_lossy().into(),
            seconds: secs,
        };
        log.push_str(&serde_json::to_string(&rec).unwrap());
        log.push('\n');
    }
    std::fs::write(raw.join("takes.jsonl"), log).unwrap();
    dir
}

#[test]
fn listening_plays_the_last_good_take_of_each_line_in_order_then_goes_back_to_the_card() {
    let dir = box_with_takes("listen");
    let mut s = Session::default();
    s.execute("record.open", json!({"box": dir.to_string_lossy()})).unwrap();
    pump_until(&mut s, |st| st["phase"] == "ready");
    s.execute("record.chapter", json!({"n": 2})).unwrap();
    s.execute("record.listen", json!({})).unwrap();
    let st = pump_until(&mut s, |st| st["listen"]["loading"] == false);
    assert_eq!(st["phase"], "listen");
    assert_eq!(st["listen"]["count"], 2, "one take per line");
    assert_eq!((st["listen"]["line"].clone(), st["listen"]["take"].clone()), (json!(1), json!(2)), "the last good take of line 1");
    assert!(st["listen"]["lineSeconds"].as_f64().unwrap() > 1.5, "the 2 s take, not the 1 s one");
    let st = pump_until(&mut s, |st| st["listen"]["line"] == 2);
    assert_eq!(st["listen"]["take"], 1, "the clipped take after it is left out");
    // a jump back to line 1 while listening
    let st = s.execute("record.listen", json!({"line": 1})).unwrap();
    assert_eq!(st["listen"]["line"], 1);
    let st = pump_until(&mut s, |st| st["phase"] != "listen");
    assert_eq!(st["phase"], "ready", "back to the card it came from");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_redo_reads_one_line_twice_and_goes_back_to_the_card() {
    let dir = box_with_takes("redo");
    let mut s = Session::default();
    s.voiceover.input = Some(Box::new(SyntheticInput::new(Synthetic::Buffer(vec![readings(&[5.0, 5.0])]))));
    s.execute("record.open", json!({"box": dir.to_string_lossy()})).unwrap();
    pump_until(&mut s, |st| st["phase"] == "ready");
    let st = s.execute("record.chapter", json!({"n": 2})).unwrap();
    let before = st["lineTakes"][0]["takes"].as_u64().unwrap();
    assert!(s.execute("record.redo", json!({"line": 3})).is_err(), "chapter 2 has two lines");
    let st = s.execute("record.redo", json!({"line": 1})).unwrap();
    assert_eq!(st["redo"], true);
    assert_eq!(st["line"], 1);
    let st = pump_until(&mut s, |st| st["phase"] == "ready" && st["pendingWrites"] == 0);
    assert_eq!(st["redo"], false);
    assert_eq!(st["lineTakes"][0]["takes"].as_u64().unwrap(), before + 2, "two readings of that line");
    assert_eq!(st["lineTakes"][1]["takes"], 2, "the other line is left alone");
    assert!(dir.join("2-sound/vo/raw/ch02/ch02-l001-t4.wav").exists(), "numbered after the takes already there");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A saved film in its own box (`<box>/hyprcut/<name>.fcproj`), with or without a script.
fn film_in_box(name: &str, script: Option<&str>) -> (PathBuf, String) {
    let dir = tmp(name);
    if let Some(sc) = script {
        std::fs::write(dir.join("5-notes").join(format!("{name}_SCRIPT.md")), sc).unwrap();
    }
    std::fs::create_dir_all(dir.join("hyprcut")).unwrap();
    let proj = dir.join("hyprcut").join(format!("{name}.fcproj"));
    let mut s = Session::default();
    s.execute("file.saveAs", json!({"path": proj.to_string_lossy()})).unwrap();
    (dir, proj.to_string_lossy().into_owned())
}

#[test]
fn opening_another_film_starts_the_page_over_on_that_films_box() {
    let (cabin, cabin_film) = film_in_box("cabin", Some(SCRIPT));
    let (door, door_film) = film_in_box("door", None);
    let mut s = Session::default();
    s.execute("file.open", json!({"path": cabin_film})).unwrap();
    s.execute("record.page", json!({"open": true})).unwrap();
    let st = pump_until(&mut s, |st| st["phase"] == "ready");
    assert!(st["scriptPath"].as_str().unwrap().starts_with(cabin.to_str().unwrap()));

    // the page stays open while another film is opened
    s.execute("file.open", json!({"path": door_film})).unwrap();
    let st = pump_until(&mut s, |st| st["phase"] == "empty");
    assert_eq!(st["box"], door.to_string_lossy().as_ref(), "the door's box, not the cabin's");
    assert_eq!(st["scriptPath"], "", "no cabin script on the door");
    assert!(st["chapters"].as_array().unwrap().is_empty());
    assert_eq!(st["missing"], true, "the door has no script yet");

    // and back: the cabin's script again
    s.execute("file.open", json!({"path": cabin_film})).unwrap();
    let st = pump_until(&mut s, |st| st["phase"] == "ready");
    assert_eq!(st["box"], cabin.to_string_lossy().as_ref());
    let _ = std::fs::remove_dir_all(&cabin);
    let _ = std::fs::remove_dir_all(&door);
}

#[test]
fn a_page_closed_on_one_film_opens_on_the_next_films_box() {
    let (cabin, cabin_film) = film_in_box("cabin2", Some(SCRIPT));
    let (door, door_film) = film_in_box("door2", None);
    let mut s = Session::default();
    s.execute("file.open", json!({"path": cabin_film})).unwrap();
    s.execute("record.page", json!({"open": true})).unwrap();
    pump_until(&mut s, |st| st["phase"] == "ready");
    s.execute("record.page", json!({"open": false})).unwrap();
    s.execute("file.open", json!({"path": door_film})).unwrap();
    s.poll_persistence();
    let st = s.execute("record.page", json!({"open": true})).unwrap();
    assert_eq!(st["box"], door.to_string_lossy().as_ref());
    let st = pump_until(&mut s, |st| st["phase"] == "empty");
    assert_eq!(st["title"], "", "nothing of the cabin is left");
    let _ = std::fs::remove_dir_all(&cabin);
    let _ = std::fs::remove_dir_all(&door);
}

/// One script per film. A file brought in becomes the film's script item (the file stays
/// where it is, nothing is copied by hand), pasted text replaces it as one undo step, and the page
/// reads the item: a new session on the film reads the same script.
#[test]
fn a_script_brought_in_or_pasted_becomes_the_films_one_script() {
    let (door, door_film) = film_in_box("door3", None);
    let elsewhere = tmp("elsewhere");
    let src = elsewhere.join("door voice-over.txt");
    std::fs::write(&src, "The door is five hundred years old.\n\nI am going to hang it anyway.").unwrap();
    let mut s = Session::default();
    s.execute("file.open", json!({"path": door_film})).unwrap();
    assert!(s.execute("record.import", json!({"path": elsewhere.join("cut.mp4").to_string_lossy()})).is_err(), "only .md or .txt");
    s.execute("record.import", json!({"path": src.to_string_lossy()})).unwrap();
    let st = pump_until(&mut s, |st| st["phase"] == "ready");
    assert!(src.exists(), "the original stays where it was");
    assert_eq!(st["chapters"].as_array().unwrap().len(), 1, "no ## heading: one chapter");
    let script = |s: &Session| crate::hyprcut_script::film_script(s).map(|it| (it.name.clone(), crate::hyprcut_script::plain_text(it.as_script().unwrap())));
    let (name, text) = script(&s).expect("the file became the film's script");
    assert_eq!(name, "door voice-over");
    assert!(text.contains("five hundred years"));
    assert!(!door.join("script").exists(), "nothing written into the box by hand: the save writes the copy");

    // pasted text replaces it, one undo step, still one script
    let pasted = "# DOOR\n\n## the door\n\nIt came out of a barn on Fyn.\n\n## the hinge\n\nThe hinge is new.";
    assert!(s.execute("record.paste", json!({"text": "   "})).is_err());
    let steps = s.history.undo.len();
    s.execute("record.paste", json!({"text": pasted})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    let st = pump_until(&mut s, |st| st["phase"] == "ready" && st["chapters"].as_array().unwrap().len() == 2);
    assert_eq!(st["hasScript"], true);
    assert_eq!(s.project.items.values().filter(|it| it.as_script().is_some()).count(), 1, "one script per film");
    assert!(script(&s).unwrap().1.contains("barn on Fyn"));

    // the page reads the item: saved and opened again, the film reads the pasted script
    s.execute("file.save", json!({})).unwrap();
    let mut again = Session::default();
    again.execute("file.open", json!({"path": door_film})).unwrap();
    again.execute("record.page", json!({"open": true})).unwrap();
    let st = pump_until(&mut again, |st| st["phase"] == "ready");
    assert_eq!(st["chapters"].as_array().unwrap().len(), 2, "the film's script, not a file");
    let _ = std::fs::remove_dir_all(&door);
    let _ = std::fs::remove_dir_all(&elsewhere);
}

/// An older film whose script is only a file in its folder adopts it as its script item.
#[test]
fn an_older_film_adopts_the_script_in_its_folder() {
    let (door, door_film) = film_in_box("door4", None);
    std::fs::create_dir_all(door.join("script")).unwrap();
    std::fs::write(door.join("script").join("door.md"), "## the door\n\nIt came out of a barn.").unwrap();
    let mut s = Session::default();
    s.execute("file.open", json!({"path": door_film})).unwrap();
    assert!(crate::hyprcut_script::film_script(&s).is_none());
    s.execute("record.page", json!({"open": true})).unwrap();
    pump_until(&mut s, |st| st["phase"] == "ready");
    let it = crate::hyprcut_script::film_script(&s).expect("adopted");
    assert_eq!(it.name, "door");
    let _ = std::fs::remove_dir_all(&door);
}

#[test]
fn an_unsaved_film_has_no_box_to_bring_a_script_into() {
    let mut s = Session::default();
    let e = s.execute("record.paste", json!({"text": "A line."})).unwrap_err().to_string();
    assert!(e.contains("save the film first"), "{e}");
    let st = s.execute("record.page", json!({"open": true})).unwrap();
    assert_eq!(st["saved"], false);
}

#[test]
fn a_box_uses_record_once_it_has_a_script_or_takes() {
    let dir = tempfile::tempdir().unwrap();
    let b = dir.path();
    std::fs::create_dir_all(b.join("5-notes")).unwrap();
    std::fs::write(b.join("5-notes/script-notes.md"), "").unwrap();
    assert_eq!(box_uses(b), (false, false), "notes about a script are not a script");
    std::fs::write(b.join("5-notes/door-script.md"), "").unwrap();
    assert_eq!(box_uses(b), (true, false));
    std::fs::remove_file(b.join("5-notes/door-script.md")).unwrap();
    std::fs::create_dir_all(out_dir(b)).unwrap();
    std::fs::write(out_dir(b).join("takes.jsonl"), "").unwrap();
    assert_eq!(box_uses(b), (false, true), "takes alone are there too");
}

#[test]
fn record_state_says_whether_the_film_has_a_script_and_takes_without_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let film = dir.path().join("tokigami").join("door.fcproj");
    std::fs::create_dir_all(dir.path().join("script")).unwrap();
    std::fs::write(dir.path().join("script/door.md"), "One line.").unwrap();
    let mut s = Session { path: Some(film.to_string_lossy().into_owned()), ..Session::default() };
    for _ in 0..500 {
        let st = s.execute("record.state", json!({})).unwrap();
        assert_eq!(st["pageOpen"], false);
        if !st["hasScript"].is_null() {
            assert_eq!((st["hasScript"].as_bool(), st["hasTakes"].as_bool()), (Some(true), Some(false)));
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the worker never answered");
}

// ------------------------------------------------- RE-03: no take is lost (lost-work-2026-12-18)

/// A session reading `readings` from chapter `n` of a box holding the cabin script.
fn reading(name: &str, n: u64, takes: &[f64]) -> (Session, PathBuf) {
    let dir = tmp(name);
    std::fs::write(dir.join("5-notes").join("cabin_SCRIPT_v7.md"), SCRIPT).unwrap();
    let mut s = Session::default();
    s.voiceover.input = Some(Box::new(SyntheticInput::new(Synthetic::Buffer(vec![readings(takes)]))));
    s.execute("record.open", json!({"box": dir.to_string_lossy()})).unwrap();
    pump_until(&mut s, |st| st["phase"] == "ready");
    s.execute("record.chapter", json!({"n": n})).unwrap();
    s.execute("record.start", json!({})).unwrap();
    (s, dir)
}

#[test]
fn quitting_with_takes_still_queued_writes_them_first() {
    let (mut s, dir) = reading("quit-queued", 1, &[5.0, 5.0]);
    pump_until(&mut s, |st| st["phase"] == "chapterDone");
    // what quit runs before the process ends
    finish_writes(&mut s);
    assert_eq!(s.hyprcut_record.pending_writes, 0);
    let wavs = std::fs::read_dir(dir.join("2-sound/vo/raw/ch01")).unwrap().count();
    assert_eq!(wavs, 2, "both takes are on the drive");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_take_write_keeps_the_audio_and_writes_it_once_the_folder_is_back() {
    let dir = tmp("write-fails");
    // a file where the chapter's folder goes: the take cannot be written
    std::fs::create_dir_all(dir.join("2-sound/vo/raw")).unwrap();
    std::fs::write(dir.join("2-sound/vo/raw/ch01"), b"in the way").unwrap();
    let (mut s, dir) = {
        std::fs::write(dir.join("5-notes").join("cabin_SCRIPT_v7.md"), SCRIPT).unwrap();
        let mut s = Session::default();
        s.voiceover.input = Some(Box::new(SyntheticInput::new(Synthetic::Buffer(vec![readings(&[5.0, 5.0])]))));
        s.execute("record.open", json!({"box": dir.to_string_lossy()})).unwrap();
        pump_until(&mut s, |st| st["phase"] == "ready");
        s.execute("record.start", json!({})).unwrap();
        (s, dir)
    };
    let st = pump_until(&mut s, |st| st["phase"] == "chapterDone" && st["pendingWrites"] == 0);
    assert_eq!(st["unsavedTakes"], 2, "{st}");
    assert_eq!(st["chapters"][0]["done"], false, "a take not on the drive does not count");
    assert!(st["error"].as_str().unwrap().contains("not saved"), "{st}");
    // the folder is back: the takes kept in memory are written
    std::fs::remove_file(dir.join("2-sound/vo/raw/ch01")).unwrap();
    finish_writes(&mut s);
    let st = s.execute("record.state", json!({})).unwrap();
    assert_eq!(st["unsavedTakes"], 0, "{st}");
    assert_eq!(st["chapters"][0]["done"], true);
    assert_eq!(std::fs::read_dir(dir.join("2-sound/vo/raw/ch01")).unwrap().count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keep_after_skip_refuses_the_take_of_the_line_left() {
    // chapter 2 has two lines; the first reading is cut short and asked again
    let (mut s, dir) = reading("skip-keep", 2, &[0.8, 5.0, 5.0]);
    pump_until(&mut s, |st| st["cue"]["cue"] == "again");
    s.execute("record.skip", json!({})).unwrap();
    assert!(s.execute("record.keep", json!({})).is_err(), "the short take belongs to the line he skipped");
    let _ = s.execute("record.stop", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn listening_and_placing_choose_the_same_take() {
    let t = |take, verdict: &str, kept| TakeRecord {
        chapter: 0,
        line: 0,
        take,
        text: "a line".into(),
        verdict: verdict.into(),
        kept,
        file: format!("/mnt/x/t{take}.wav"),
        seconds: 1.0,
    };
    // take 1 was clipped and kept by hand, take 2 is good
    let takes = vec![t(1, "clipped", true), t(2, "good", false)];
    let placed = crate::hyprcut_record_place::pick(&takes, Some(0));
    let r = Recorder { script: parse_script("## A\n\nA line.\n"), takes, ..Recorder::default() };
    let heard = good_takes_in_order(&r, 0);
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].take, placed[0].take, "what he heard is what lands on the timeline");
}
