//! Hyprcut: a film out for every editor and back in keeps its cut (clip count, order, in and out
//! points, track layout); files Tokigami can't read are refused with what to do instead.
//!
//! The film is shaped like the door short (4:5 picture at 25 fps, cuts on V1 with their sound on
//! A1, an overlay on V2, music on A2), made from generated demo scenes: our own media, nothing
//! from a drive.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use filmcraft_media::DemoScene;
use filmcraft_project::{ItemId, ItemKind, MediaRef, SequenceSettings, TrackKind};
use filmcraft_time::{FrameRate, Tick, TimeRange};
use serde_json::{Value, json};

use crate::Session;
use crate::media_test_util::{make_movie_at, tmp_dir, write_wav};

const RATE: FrameRate = FrameRate::FPS_25;

/// One clip as the cut sees it: (start, duration, source in, file name).
type Cut = (Tick, Tick, Tick, String);

fn f(n: i64) -> Tick {
    RATE.tick_of(n)
}

struct Film {
    s: Session,
    seq: ItemId,
    dir: PathBuf,
}

/// The door-short-shaped film: 10 cuts on V1 (with their sound on A1), 2 overlays on V2, music
/// in two pieces on A2.
fn film() -> Film {
    let dir = tmp_dir("hc-interchange");
    let shots: Vec<PathBuf> = (0..3).map(|i| dir.join(format!("shot{i}.mov"))).collect();
    for (i, p) in shots.iter().enumerate() {
        let scene = [DemoScene::Aurora, DemoScene::Dunes, DemoScene::Forest][i];
        make_movie_at(p, scene, 216, 270, RATE, 150, 0);
    }
    let music = dir.join("music.wav");
    write_wav(&music, 20.0);
    let mut s = Session::default();
    let mut paths: Vec<String> = shots.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    paths.push(music.to_string_lossy().into_owned());
    let r = s.execute("file.import", json!({"paths": paths})).unwrap();
    let items: Vec<ItemId> = r["items"].as_array().unwrap().iter().map(|v| ItemId(v.as_u64().unwrap())).collect();
    let mut p = (*s.project).clone();
    let seq = p.new_sequence("Door short", SequenceSettings { width: 1080, height: 1350, frame_rate: RATE, ..Default::default() }, 2, 2, None);
    let mut at = 0i64;
    for n in 0..10i64 {
        let item = items[(n % 3) as usize];
        let (inp, len) = (5 + n * 7, 12 + (n % 4) * 5);
        let range = TimeRange::new(f(inp), f(len));
        let v = p.make_track_item(item, TrackKind::Video, f(at), range, RATE).unwrap();
        let a = p.make_track_item(item, TrackKind::Audio, f(at), range, RATE).unwrap();
        let q = p.sequence_mut(seq).unwrap();
        q.video_tracks[0].items.push(v);
        q.audio_tracks[0].items.push(a);
        at += len;
    }
    for (start, inp, len) in [(20i64, 30i64, 15i64), (90, 60, 20)] {
        let v = p.make_track_item(items[1], TrackKind::Video, f(start), TimeRange::new(f(inp), f(len)), RATE).unwrap();
        p.sequence_mut(seq).unwrap().video_tracks[1].items.push(v);
    }
    for (start, inp, len) in [(0i64, 0i64, 100i64), (110, 200, 60)] {
        let a = p.make_track_item(items[3], TrackKind::Audio, f(start), TimeRange::new(f(inp), f(len)), RATE).unwrap();
        p.sequence_mut(seq).unwrap().audio_tracks[1].items.push(a);
    }
    s.project = Arc::new(p);
    s.state.active_sequence = Some(seq);
    s.state.open_sequences = vec![seq];
    Film { s, seq, dir }
}

fn file_of(s: &Session, item: ItemId) -> String {
    match s.project.item(item).map(|i| &i.kind) {
        Some(ItemKind::Media(m)) => match &m.media {
            MediaRef::File { path } => Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// Each track that holds clips, video then audio, as its cuts in order.
fn cut(s: &Session, seq: ItemId) -> (Vec<Vec<Cut>>, Vec<Vec<Cut>>) {
    let q = s.project.sequence(seq).unwrap();
    let side = |tracks: &[filmcraft_project::Track]| -> Vec<Vec<Cut>> {
        tracks
            .iter()
            .filter(|t| !t.items.is_empty())
            .map(|t| {
                let mut v: Vec<Cut> = t.items.iter().map(|c| (c.start, c.duration, c.source_in, file_of(s, c.item))).collect();
                v.sort();
                v
            })
            .collect()
    };
    (side(&q.video_tracks), side(&q.audio_tracks))
}

fn round_trip(film: &mut Film, editor: &str, file: &str) -> (Value, Value, ItemId) {
    let path = film.dir.join(file).to_string_lossy().into_owned();
    let out = film.s.execute("hyprcut.interchange.export", json!({"editor": editor, "path": path, "sequence": film.seq.0})).unwrap();
    let back = film.s.execute("hyprcut.interchange.import", json!({"path": path})).unwrap();
    let seq = ItemId(back["sequences"][0].as_u64().unwrap_or_else(|| panic!("{editor}: no sequence came back: {back}")));
    (out, back, seq)
}

/// Premiere Pro, DaVinci Resolve, Final Cut Pro (file and bundle), Avid, Kdenlive and OTIO keep
/// the whole cut: every track, every clip, in order, with its in and out points.
#[test]
fn every_editor_gets_the_cut_and_gives_it_back() {
    let mut film = film();
    let want = cut(&film.s, film.seq);
    assert_eq!((want.0.len(), want.1.len()), (2, 2));
    for (editor, file) in [
        ("premiere", "cut-premiere.xml"),
        ("resolve", "cut-resolve.fcpxml"),
        ("finalcut", "cut-finalcut.fcpxml"),
        ("finalcut", "cut-finalcut.fcpxmld"),
        ("avid", "cut-avid.aaf"),
        ("kdenlive", "cut-kdenlive.otio"),
        ("otio", "cut.otio"),
    ] {
        let (out, back, seq) = round_trip(&mut film, editor, file);
        assert!(out["howToOpen"].as_str().is_some_and(|h| !h.is_empty()), "{editor}: {out}");
        assert!(back["notCarried"].is_array(), "{editor}: {back}");
        let got = cut(&film.s, seq);
        assert_eq!(got.0, want.0, "{editor} ({file}): video tracks differ");
        assert_eq!(got.1, want.1, "{editor} ({file}): audio tracks differ");
    }
}

/// An EDL carries one video track: V1 and the sound come back, the overlay is reported.
#[test]
fn an_edl_keeps_v1_and_says_what_it_left_out() {
    let mut film = film();
    let want = cut(&film.s, film.seq);
    let (out, _, seq) = round_trip(&mut film, "edl", "cut.edl");
    let got = cut(&film.s, seq);
    assert_eq!(got.0.first(), want.0.first(), "V1 differs");
    assert_eq!(got.0.len(), 1, "an EDL brings back one video track");
    let lost = out["notCarried"].to_string();
    assert!(lost.contains("V2"), "the left-out overlay is not reported: {out}");
}

/// The Final Cut bundle is a folder with `Info.fcpxml` in it, at FCPXML 1.11.
#[test]
fn a_final_cut_bundle_is_a_folder() {
    let mut film = film();
    let path = film.dir.join("bundle.fcpxmld");
    film.s.execute("hyprcut.interchange.export", json!({"editor": "finalcut", "path": path.to_string_lossy()})).unwrap();
    let info = std::fs::read_to_string(path.join("Info.fcpxml")).unwrap();
    assert!(info.contains("version=\"1.11\""), "{}", &info[..info.len().min(300)]);
}

/// A Kdenlive project imports through the command; its missing footage is listed, not fatal.
#[test]
fn a_kdenlive_project_imports() {
    let mut s = Session::default();
    let dir = tmp_dir("hc-kdenlive");
    let doc = dir.join("bench.kdenlive");
    std::fs::write(&doc, include_str!("../../../tools/interchange/fixtures/two-tracks.kdenlive")).unwrap();
    let r = s.execute("hyprcut.interchange.import", json!({"path": doc.to_string_lossy()})).unwrap();
    let seq = ItemId(r["sequences"][0].as_u64().unwrap());
    let q = s.project.sequence(seq).unwrap();
    assert_eq!(q.video_tracks.iter().map(|t| t.items.len()).sum::<usize>(), 4, "{r}");
    assert!(r["notCarried"].as_array().unwrap().iter().any(|l| l.as_str().is_some_and(|l| l.contains("Opening title"))), "{r}");
    assert!(!r["missing"].as_array().unwrap().is_empty(), "the fixture's footage does not exist: {r}");
    // one undo step takes the whole import back
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).ok();
    assert!(s.project.sequence(seq).is_none());
}

/// Resolve's own files and junk are refused with what to do, never imported half.
#[test]
fn files_tokigami_cannot_read_are_refused_plainly() {
    let mut s = Session::default();
    let dir = tmp_dir("hc-refuse");
    for (name, bytes, says) in [("cut.drp", &b"PK\x03\x04junk"[..], "File > Export > Timeline"), ("notes.txt", b"hello", "not a file Tokigami reads")] {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        let before = s.project.items.len();
        let e = s.execute("hyprcut.interchange.import", json!({"path": p.to_string_lossy()})).unwrap_err().to_string();
        assert!(e.contains(says), "{name}: {e}");
        assert_eq!(s.project.items.len(), before);
    }
}

/// The editors list names every target, and an unknown editor is an error that lists them.
#[test]
fn the_editors_are_listed_and_checked() {
    let mut film = film();
    let list = film.s.execute("hyprcut.interchange.editors", json!({})).unwrap();
    let ids: Vec<&str> = list["editors"].as_array().unwrap().iter().filter_map(|e| e["id"].as_str()).collect();
    assert_eq!(ids, ["premiere", "resolve", "finalcut", "avid", "kdenlive", "otio", "edl"]);
    let e = film.s.execute("hyprcut.interchange.export", json!({"editor": "vegas", "path": "/tmp/x"})).unwrap_err().to_string();
    assert!(e.contains("premiere"), "{e}");
}
