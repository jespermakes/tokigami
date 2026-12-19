// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the lean film file: exact times, our header, the round trip on every fixture film.

use super::*;
use std::path::PathBuf;

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "fcproj" || x == "tokigami"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        .collect();
    out.sort();
    assert!(!out.is_empty());
    out
}

/// What the stock encoder writes for a film today (fixtures are older schemas).
fn stock(bytes: &[u8]) -> Vec<u8> {
    let loaded = crate::decode(bytes).unwrap();
    crate::encode_with_view(&loaded.project, loaded.view.as_ref(), false)
}

fn same_film(a: &[u8], b: &[u8]) -> bool {
    let (a, b) = (crate::decode(a).unwrap(), crate::decode(b).unwrap());
    serde_json::to_value(&a.project).unwrap() == serde_json::to_value(&b.project).unwrap()
        && serde_json::to_value(&a.view).unwrap() == serde_json::to_value(&b.view).unwrap()
}

/// Ticks at frame or sample `n` of a rate `num/den`, rounded as the editor rounds.
fn at(n: i64, num: i64, den: i64) -> i64 {
    let t = i128::from(n) * TPS * i128::from(den);
    i64::try_from(div_round(t, i128::from(num))).unwrap()
}

#[test]
fn times_come_back_exactly_at_every_frame_and_sample_rate() {
    let video = [(24000, 1001), (30000, 1001), (60000, 1001), (120000, 1001), (24, 1), (25, 1), (30, 1), (48, 1), (50, 1), (60, 1), (120, 1), (15, 1), (12, 1)];
    let audio = [
        (8000, 1),
        (11025, 1),
        (16000, 1),
        (22050, 1),
        (32000, 1),
        (37800, 1),
        (44100, 1),
        (47952, 1),
        (48000, 1),
        (88200, 1),
        (96000, 1),
        (176400, 1),
        (192000, 1),
        (44056, 1),
    ];
    // frames near the start, around an hour, around ten hours, and before zero
    let mut checked = 0;
    for (num, den) in video.iter().chain(&audio) {
        let ten_hours = 10 * 3600 * num / den;
        let ns = (0..2000).chain(107_000..109_000).chain(ten_hours - 500..ten_hours).chain([-1, -2, -1001, -48000]);
        for n in ns {
            let t = at(n, *num, *den);
            let text = ticks_to_seconds(t);
            assert_eq!(seconds_to_ticks(&text), Some(t), "{num}/{den} frame {n}: {t} ticks written as {text}");
            let places = text.split_once('.').map_or(0, |(_, f)| f.len());
            assert!(places <= MAX_PLACES as usize, "{text}");
            checked += 1;
        }
    }
    // and any tick at all, spread over the editor's whole range
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let t = (x as i64) / 4;
        assert_eq!(seconds_to_ticks(&ticks_to_seconds(t)), Some(t), "{t}");
        checked += 1;
    }
    assert!(checked > 300_000);
}

#[test]
fn whole_frames_read_short_and_agent_seconds_land_on_their_tick() {
    // a frame at 25 fps is a short decimal; a 29.97 frame needs the places it needs, no more
    assert_eq!(ticks_to_seconds(at(101, 25, 1)), "4.04");
    assert_eq!(ticks_to_seconds(0), "0.0");
    assert_eq!(ticks_to_seconds(at(3, 1, 1)), "3.0");
    assert!(ticks_to_seconds(at(1, 30000, 1001)).len() > ticks_to_seconds(at(1, 25, 1)).len());
    // seconds an agent types read to the nearest tick, without floating point
    for (text, ticks) in [("1.5", TPS * 3 / 2), ("4", TPS * 4), ("-0.5", -TPS / 2), ("1e-3", TPS / 1000), ("2.5E1", TPS * 25), ("0.000", 0)] {
        assert_eq!(seconds_to_ticks(text), Some(ticks as i64), "{text}");
    }
    for bad in ["", "-", ".5", "5.", "1..2", "abc", "1e", "0x10"] {
        assert_eq!(seconds_to_ticks(bad), None, "{bad}");
    }
}

#[test]
fn every_fixture_film_written_lean_reopens_as_the_same_film() {
    for (name, bytes) in fixtures() {
        let compact = stock(&bytes);
        let lean = write(&compact).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(is_lean(&lean), "{name}: our header");
        assert!(same_film(&lean, &compact), "{name}");
        // lean is smaller than the same film laid out the FilmCraft way
        let readable = crate::hyprcut_readable::layout(&compact);
        assert!(lean.len() < readable.len(), "{name}: {} vs {}", lean.len(), readable.len());
        // a resave of the reopened film writes the same bytes
        assert_eq!(write(&stock(&lean)).unwrap(), lean, "{name}: a resave changes the file");
        // FilmCraft's own reader refuses it: that is what our header costs
        assert!(craft_fcproj_format::decode::<Project>(&lean).is_err(), "{name}");
    }
}

/// The fast writer gives the bytes the first one gave (kept in `hyprcut_lean_reference.rs`), on every
/// fixture film, the made-up film with moved, default and missing standard effects, the pinned
/// 18 Dec film, and each lean film written back as `.fcproj`.
#[test]
fn the_fast_writer_writes_the_bytes_the_first_one_wrote() {
    let pinned = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures-lean/film-2026-12-18.fcproj");
    let mut films: Vec<(String, Vec<u8>)> = fixtures().into_iter().map(|(n, b)| (n, stock(&b))).collect();
    films.push(("made-up film".into(), film()));
    films.push(("pinned 18 Dec film".into(), stock(&std::fs::read(pinned).unwrap())));
    for (name, compact) in films {
        let fast = write(&compact).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(fast, reference::write(&compact).unwrap(), "{name}: the fast writer wrote other bytes");
        let again = stock(&fast);
        assert_eq!(write(&again).unwrap(), reference::write(&again).unwrap(), "{name}, resaved: other bytes");
    }
}

/// A film with one sequence (the `v1-edit` fixture's, upgraded) and three more video clips: one
/// whose Motion moved, one at its defaults, one that carries no standard effects; each with a marker.
fn film() -> Vec<u8> {
    let p = crate::decode(&std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1-edit.fcproj")).unwrap()).unwrap().project;
    let mut v = serde_json::to_value(&p).unwrap();
    let mut next = v["next_id"].as_u64().unwrap();
    let mut moved = filmcraft_project::effect::intrinsic_video();
    moved[0].params.insert("rotation".into(), filmcraft_project::Param::new(filmcraft_project::ParamValue::Float(12.0)));
    let lists = [serde_json::to_value(moved).unwrap(), serde_json::to_value(filmcraft_project::effect::intrinsic_video()).unwrap(), json!([])];
    let seq = v["items"].as_object_mut().unwrap().values_mut().find_map(|i| i["kind"].get_mut("Sequence")).expect("a sequence in v1-edit");
    let marker = seq["markers"][0].clone();
    let template = seq["video_tracks"][0]["items"][0].clone();
    for (k, effects) in lists.into_iter().enumerate() {
        let mut c = template.clone();
        let mut m = marker.clone();
        m["id"] = json!(next);
        m["start"] = json!(at(7, 48000, 1));
        c["id"] = json!(next + 1);
        next += 2;
        c["start"] = json!(at(100 * (k as i64 + 1), 25, 1));
        c["duration"] = json!(at(50, 25, 1));
        c["source_in"] = json!(at(3, 30000, 1001));
        c["effects"] = effects;
        c["markers"] = json!([m]);
        seq["video_tracks"][0]["items"].as_array_mut().unwrap().push(c);
    }
    v["next_id"] = json!(next);
    let p: Project = serde_json::from_value(v).unwrap();
    crate::encode(&p, false)
}

#[test]
fn standard_effects_at_their_defaults_and_default_fields_are_left_out_and_come_back() {
    let compact = film();
    let lean = write(&compact).unwrap();
    assert!(same_film(&lean, &compact));
    let text = String::from_utf8(lean.clone()).unwrap();
    let doc: Value = serde_json::from_slice(&expand(&lean).unwrap()).unwrap();
    let ours: Value = serde_json::from_str(&text).unwrap();
    // the header says where seconds are and holds the standard effects
    assert_eq!(ours["format"], FORMAT);
    assert!(ours["seconds"].as_array().is_some_and(|a| a.iter().any(|p| p.as_str().is_some_and(|p| p.ends_with("start")))), "{}", ours["seconds"]);
    assert!(ours["standard_effects"]["video"]["effects"].as_array().is_some_and(|a| a.len() == 3));
    // times are seconds in the file and ticks after reading
    assert!(text.contains("\"start\": 4.0") && text.contains("\"duration\": 2.0"), "times in seconds");
    assert!(!text.contains(&format!("{}", at(100, 25, 1))), "no tick count of a clip start is left");
    // the moved Motion is written, its Opacity and Time Remapping at defaults are not
    let lean_clips = |d: &Value| -> Vec<Value> {
        let seq = d["project"]["items"].as_object().unwrap().values().find_map(|i| i["kind"].get("Sequence")).cloned().unwrap();
        seq["video_tracks"][0]["items"].as_array().cloned().unwrap()
    };
    let in_file = lean_clips(&ours);
    let n = in_file.len();
    let ids = |c: &Value| {
        c.get("effects")
            .and_then(Value::as_array)
            .map(|l| l.iter().map(|e| e["effect"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    assert_eq!(ids(&in_file[n - 3]), ["motion"], "only the moved effect is written");
    assert!(ids(&in_file[n - 2]).is_empty(), "standard effects at defaults are not written");
    assert_eq!(in_file[n - 1].get(AS_WRITTEN), Some(&json!(true)), "a clip without standard effects says so");
    // and they all come back as they were
    let back = lean_clips(&doc);
    assert_eq!(ids(&back[n - 3]), ["motion", "opacity", "time_remap"]);
    assert_eq!(ids(&back[n - 2]), ["motion", "opacity", "time_remap"]);
    assert!(ids(&back[n - 1]).is_empty());
    // a field at its default is not written (a clip's `reverse` is false unless reversed)
    assert!(in_file.iter().all(|c| c.get("reverse").is_none()), "defaults out");
}

#[test]
fn a_film_from_a_newer_layout_is_refused_and_damaged_seconds_are_not_misread() {
    let lean = write(&film()).unwrap();
    let text = String::from_utf8(lean).unwrap();
    let newer = text.replacen("\"version\": 1", "\"version\": 99", 1);
    assert!(matches!(crate::decode(newer.as_bytes()), Err(crate::FormatError::Corrupt(m)) if m.contains("newer")));
    let damaged = text.replacen("\"start\": 4.0", "\"start\": \"4.0\"", 1);
    assert!(crate::decode(damaged.as_bytes()).is_err(), "a time that is not a number does not read");
    // an agent's hand edit in seconds lands on its tick
    let moved = text.replacen("\"start\": 4.0", "\"start\": 4.5", 1);
    let doc: Value = serde_json::from_slice(&expand(moved.as_bytes()).unwrap()).unwrap();
    assert!(doc.to_string().contains(&format!("\"start\":{}", TPS * 9 / 2)));
}

/// A tool that rewrites a lean film may put its top-level keys in another order (Python with
/// `sort_keys`, a JSON editor): JSON keys have no order, so it is the same film and must open.
/// Found in the film review of 18 Dec 2026: it was refused as "not a FilmCraft project".
#[test]
fn a_lean_film_with_its_keys_in_another_order_reads_as_the_same_film() {
    let compact = film();
    let lean = write(&compact).unwrap();
    let doc: Map<String, Value> = serde_json::from_slice(&lean).unwrap();
    let order = ["project", "version", "seconds", "view", "generator", "standard_effects", "schema_version", "format"];
    // written by hand: a serde_json map would sort the keys and put `format` first again
    let fields: Vec<String> = order.iter().filter_map(|k| doc.get(*k).map(|v| format!("{}: {v}", json!(k)))).collect();
    assert_eq!(fields.len(), doc.len(), "every key moved");
    let text = format!("{{{}}}", fields.join(",\n")).into_bytes();
    assert!(text.starts_with(b"{\"project\""));
    assert!(same_film(&text, &compact), "a lean film with its keys moved is the same film");
    // a .fcproj that only mentions our format's name (a clip named after it) stays a .fcproj
    let mut v: Value = serde_json::from_slice(&compact).unwrap();
    v["project"]["name"] = json!(FORMAT);
    let named = serde_json::to_vec(&v).unwrap();
    assert!(!is_lean(&named));
    assert!(same_film(&named, &named));
}

/// A lean film leaves out every field at the default its type fills in. Should an upstream merge
/// change such a default, every lean film he saved before it would open with the new value, and
/// nothing would say so: a fresh round trip (the tests above) cannot see it, because it writes and
/// reads with the same types. So two files are pinned, both written from [`film`] on 18 Dec 2026
/// (schema 22, lean layout 1): the stock `.fcproj`, every field written out, and the lean film. They
/// must read as the same film in every later build. If this fails after an upstream merge, a
/// default changed: put the old value back for lean films (the reader can fill it in for films of
/// the older schema) before shipping. `HYPRCUT_BLESS_LEAN=1` writes the pair again; only do that
/// on purpose.
#[test]
fn a_lean_film_written_on_18_dec_still_reads_as_its_stock_twin() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures-lean");
    let (stock_path, lean_path) = (dir.join("film-2026-12-18.fcproj"), dir.join("film-2026-12-18.tokigami"));
    if std::env::var("HYPRCUT_BLESS_LEAN").is_ok_and(|v| v == "1") {
        let compact = film();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&stock_path, &compact).unwrap();
        std::fs::write(&lean_path, write(&compact).unwrap()).unwrap();
    }
    let (stock_film, lean_film) = (std::fs::read(&stock_path).unwrap(), std::fs::read(&lean_path).unwrap());
    assert!(is_lean(&lean_film) && !is_lean(&stock_film));
    assert!(lean_film.len() * 10 < crate::hyprcut_readable::layout(&stock_film).len() * 9, "the pinned film leaves fields out");
    assert!(same_film(&lean_film, &stock_film), "a default changed since 18 Dec 2026: lean films saved before would read differently");
}

/// Every `i64` field of the film is a time or listed in [`NOT_TIMES`]. A new one fails here until
/// it is put in one list or the other: written as seconds by mistake it would still read back.
#[test]
fn every_i64_field_is_known_to_be_a_time_or_not() {
    const TIMES: &[(&str, &str)] = &[
        ("Caption", "duration"),
        ("Caption", "start"),
        ("GraphicMeta", "designDuration"),
        ("GraphicMeta", "designIn"),
        ("GraphicMeta", "intro"),
        ("GraphicMeta", "outro"),
        ("ItemKind.AdjustmentLayer", "duration"),
        ("Keyframe", "time"),
        ("Marker", "duration"),
        ("Marker", "start"),
        ("MediaClip", "mark_in"),
        ("MediaClip", "mark_out"),
        ("MediaInfo", "duration"),
        ("MediaInfo", "start_timecode"),
        ("Narration", "speechDuration"),
        ("ProjectSettings", "default_audio_transition_duration"),
        ("ProjectSettings", "default_still_duration"),
        ("Roll", "easeIn"),
        ("Roll", "easeOut"),
        ("Roll", "postroll"),
        ("Roll", "preroll"),
        ("ScriptMark", "source_time"),
        ("ScriptTake", "thumbnail_time"),
        ("Sequence", "mark_in"),
        ("Sequence", "mark_out"),
        ("Sequence", "start_timecode"),
        ("SplitMarks", "audioIn"),
        ("SplitMarks", "audioOut"),
        ("SplitMarks", "videoIn"),
        ("SplitMarks", "videoOut"),
        ("TimeRange", "duration"),
        ("TimeRange", "start"),
        ("TrackItem", "duration"),
        ("TrackItem", "frame_hold"),
        ("TrackItem", "source_in"),
        ("TrackItem", "start"),
        ("Transition", "duration"),
        ("Transition", "start"),
        ("Word", "end"),
        ("Word", "start"),
    ];
    let ctx = Ctx::new(Mode::Explore);
    assert!(trace::explore::<Project>(&ctx, 4000).finished);
    let reg = ctx.reg.borrow();
    let i64_in = |s: &trace::Shape| -> bool {
        fn has(s: &trace::Shape) -> bool {
            match s {
                trace::Shape::Int(trace::Int::I64) => true,
                trace::Shape::Option(i) | trace::Shape::Seq(i) => has(i),
                trace::Shape::Tuple(v) => v.iter().any(has),
                _ => false,
            }
        }
        has(s)
    };
    let mut unknown = Vec::new();
    for t in &reg.types {
        let Kind::Struct(def) = &t.kind else { continue };
        for f in def.fields.iter().filter(|f| i64_in(&f.shape)) {
            let k = (t.name.as_str(), f.name);
            if !TIMES.contains(&k) && !NOT_TIMES.contains(&k) {
                unknown.push(format!("{}.{}", k.0, k.1));
            }
        }
    }
    assert!(unknown.is_empty(), "i64 fields neither a time nor listed in NOT_TIMES: {unknown:?}");
}

/// Copies of real films (the door short, the cabin film), when `HYPRCUT_LEAN_FILMS` names them
/// (paths split by `:`). Never his films themselves: copies in a scratch folder.
#[test]
fn real_film_copies_written_lean_reopen_as_the_same_film() {
    let Ok(list) = std::env::var("HYPRCUT_LEAN_FILMS") else {
        eprintln!("HYPRCUT_LEAN_FILMS not set: no real film copies to check here");
        return;
    };
    for path in list.split(':').filter(|p| !p.is_empty()) {
        let bytes = std::fs::read(path).unwrap();
        let compact = stock(&bytes);
        let t0 = std::time::Instant::now();
        let lean = write(&compact).unwrap_or_else(|e| panic!("{path}: {e}"));
        let write_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t1 = std::time::Instant::now();
        let back = crate::decode(&lean).unwrap();
        let read_ms = t1.elapsed().as_secs_f64() * 1000.0;
        let t2 = std::time::Instant::now();
        let _ = crate::decode(&compact).unwrap();
        let stock_read_ms = t2.elapsed().as_secs_f64() * 1000.0;
        assert!(same_film(&lean, &compact), "{path}");
        let t3 = std::time::Instant::now();
        let first = reference::write(&compact).unwrap_or_else(|e| panic!("{path}: {e}"));
        let first_ms = t3.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(lean, first, "{path}: the fast writer wrote other bytes than the first one");
        assert_eq!(write(&stock(&lean)).unwrap(), lean, "{path}: a resave changes the file");
        // once the defaults are learnt: the best of three, against the stock encoder and the laid-out copy
        let best = |f: &dyn Fn()| {
            (0..3)
                .map(|_| {
                    let t = std::time::Instant::now();
                    f();
                    t.elapsed().as_secs_f64() * 1000.0
                })
                .fold(f64::INFINITY, f64::min)
        };
        let loaded = crate::decode(&compact).unwrap();
        let lean_ms = best(&|| drop(write(&compact).unwrap()));
        let stock_ms = best(&|| drop(crate::encode_with_view(&loaded.project, loaded.view.as_ref(), false)));
        let readable_ms = best(&|| drop(crate::hyprcut_readable::layout(&crate::encode_with_view(&loaded.project, loaded.view.as_ref(), false))));
        eprintln!("{path}: once learnt, lean write {lean_ms:.0} ms, stock encode {stock_ms:.0} ms, laid out {readable_ms:.0} ms");
        let readable = crate::hyprcut_readable::layout(&compact);
        eprintln!(
            "{path}: compact {} B, readable {} B ({} lines), lean {} B ({} lines); lean write {write_ms:.0} ms (the first writer {first_ms:.0} ms), lean read {read_ms:.0} ms, stock read {stock_read_ms:.0} ms; {} clips",
            compact.len(),
            readable.len(),
            readable.iter().filter(|b| **b == b'\n').count() + 1,
            lean.len(),
            lean.iter().filter(|b| **b == b'\n').count() + 1,
            back.project.sequences().count()
        );
        if let Ok(dir) = std::env::var("HYPRCUT_LEAN_OUT") {
            let name = std::path::Path::new(path).file_stem().unwrap().to_string_lossy().into_owned();
            std::fs::write(format!("{dir}/{name}.tokigami"), &lean).unwrap();
            std::fs::write(format!("{dir}/{name}.readable.tokigami"), &readable).unwrap();
        }
    }
}

/// What telling a stock film from a lean one costs (SP-11 B24). `cargo test -p filmcraft-format
/// --release is_lean_bench -- --ignored --nocapture`.
#[test]
#[ignore = "a micro-bench, not a check"]
fn is_lean_bench() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures-lean");
    let stock = std::fs::read(dir.join("film-2026-12-18.fcproj")).unwrap();
    // a 1.5 MB film, as the cabin film is
    let mut big: Value = serde_json::from_slice(&stock).unwrap();
    big["project"]["notes"] = json!("x".repeat(1_500_000));
    let big = serde_json::to_vec(&big).unwrap();
    let t = std::time::Instant::now();
    for _ in 0..200 {
        assert!(!is_lean(std::hint::black_box(&big)));
    }
    println!("is_lean_bench: {:.1} us per stock film of {} bytes", t.elapsed().as_secs_f64() * 1e6 / 200.0, big.len());
}

/// RE-17 (A56): a lean film whose header lost its `seconds` list is refused, not read with its
/// seconds taken as ticks (4 seconds read as 4 ticks would put every clip at the very start).
#[test]
fn a_lean_film_without_its_seconds_list_is_refused() {
    let (name, compact) = fixtures().into_iter().next().expect("a fixture");
    let lean = write(&stock(&compact)).unwrap();
    assert!(expand(&lean).is_ok(), "{name}");
    let mut doc: Value = serde_json::from_slice(&lean).unwrap();
    doc.as_object_mut().unwrap().remove("seconds");
    let e = expand(&serde_json::to_vec(&doc).unwrap()).unwrap_err();
    assert!(e.contains("seconds"), "{e}");
}
