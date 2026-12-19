//! Hyprcut: the Kdenlive reader on our own fixture (`tools/interchange/fixtures/two-tracks.kdenlive`,
//! provenance in its `.attribution`), and on junk.

use filmcraft_interchange::hyprcut_interchange::{Source, detect, import_kdenlive, not_carried};
use filmcraft_interchange::{ImportOptions, Imported};
use filmcraft_project::{ItemKind, MediaRef, Sequence};
use filmcraft_time::{FrameRate, Tick};

const FIXTURE: &str = include_str!("../../../../tools/interchange/fixtures/two-tracks.kdenlive");

fn read() -> (Imported, Vec<String>, filmcraft_interchange::Report) {
    let (imported, report) = import_kdenlive(FIXTURE.as_bytes(), &ImportOptions::default()).expect("the fixture reads");
    let lost = not_carried(&report);
    (imported, lost, report)
}

fn seq(imported: &Imported) -> &Sequence {
    imported.project.sequence(imported.sequences[0]).expect("a sequence")
}

fn f(n: i64) -> Tick {
    FrameRate::FPS_25.tick_of(n)
}

#[test]
fn tracks_clips_and_trims_come_across() {
    let (imported, _, _) = read();
    let s = seq(&imported);
    assert_eq!(imported.project.item(imported.sequences[0]).map(|i| i.name.as_str()), Some("Bench cut"));
    assert_eq!(s.settings.frame_rate, FrameRate::FPS_25);
    assert_eq!((s.video_tracks.len(), s.audio_tracks.len()), (2, 1));
    assert_eq!(s.video_tracks[0].name, "Picture");
    assert_eq!(s.audio_tracks[0].name, "Dialogue");
    let v1 = &s.video_tracks[0].items;
    let starts: Vec<Tick> = v1.iter().map(|c| c.start).collect();
    // the mix cuts the plank at frame 95 (its mix cut), the saw starts there with its head trimmed
    assert_eq!(starts, vec![f(0), f(95), f(190), f(250)]);
    assert_eq!(v1[0].duration, f(95));
    assert_eq!(v1[1].source_in, f(30));
    assert_eq!(v1[1].end(), f(190));
    // the 2x clip: in point 25 frames of output is 2 s of media
    assert!((v1[3].speed - 2.0).abs() < 1e-9);
    assert_eq!(v1[3].source_in, f(50));
    assert_eq!(s.video_tracks[0].transitions.iter().filter(|t| t.from.is_some() && t.to.is_some()).count(), 1);
}

#[test]
fn sound_links_and_markers_come_across() {
    let (imported, _, _) = read();
    let s = seq(&imported);
    let a1 = &s.audio_tracks[0].items;
    assert_eq!(a1.len(), 2);
    assert!((a1[0].gain_db + 6.0).abs() < 1e-9);
    assert!((a1[1].gain_db + 3.0).abs() < 1e-9);
    assert!(a1[0].link.is_some() && a1[0].link == s.video_tracks[0].items[0].link);
    assert!(s.audio_tracks[0].transitions.iter().any(|t| t.from.is_none() && t.to == Some(a1[1].id)));
    let names: Vec<&str> = s.markers.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, vec!["Act one", "Act two"]);
    assert_eq!(s.markers[1].start, f(150));
    let files: Vec<String> = imported
        .project
        .items
        .values()
        .filter_map(|i| match &i.kind {
            ItemKind::Media(m) => match &m.media {
                MediaRef::File { path } => Some(path.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(files.contains(&"/films/bench/media/plank.mov".to_string()), "{files:?}");
    assert_eq!(files.iter().filter(|p| p.ends_with("saw.mov")).count(), 1, "the 2x clip shares the file's item");
}

#[test]
fn what_did_not_come_across_is_named() {
    let (_, lost, _) = read();
    let all = lost.join("\n");
    for needle in ["Opening title", "position and zoom", "keyframed clip volume", "transition between two tracks"] {
        assert!(all.contains(needle), "{needle} missing from:\n{all}");
    }
}

#[test]
fn the_fixture_is_detected_by_name_and_by_bytes() {
    assert_eq!(detect("cut.kdenlive", b""), Some(Source::Kdenlive));
    assert_eq!(detect("cut.mlt", FIXTURE.as_bytes()), Some(Source::Kdenlive));
    assert_eq!(detect("cut.drp", b"PK"), Some(Source::ResolveOwn));
}

/// Never panic on junk: truncations, flipped bytes and hostile values.
#[test]
fn junk_never_panics() {
    let bytes = FIXTURE.as_bytes();
    for cut in (0..bytes.len()).step_by(97) {
        let _ = import_kdenlive(&bytes[..cut], &ImportOptions::default());
    }
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..300 {
        let mut b = bytes.to_vec();
        for _ in 0..8 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let at = (seed as usize) % b.len();
            b[at] = (seed >> 32) as u8;
        }
        let _ = import_kdenlive(&b, &ImportOptions::default());
    }
    for hostile in [
        FIXTURE.replace("out=\"00:00:03.960\"", "out=\"99999999999999:00:00.000\""),
        FIXTURE.replace("<blank length=\"150\"/>", "<blank length=\"-9223372036854775808\"/>"),
        FIXTURE.replace("frame_rate_num=\"25\"", "frame_rate_num=\"0\""),
        FIXTURE.replace("\"warp_speed\">2", "\"warp_speed\">NaN"),
        FIXTURE.replace("\"pos\": 150", "\"pos\": -99999999999999"),
        FIXTURE.replace("producer=\"chain0\"", "producer=\"{0b7c6f2e-0000-4000-8000-000000000001}\""),
    ] {
        let _ = import_kdenlive(hostile.as_bytes(), &ImportOptions::default());
    }
}

/// A real project, when one is named: `HYPRCUT_KDENLIVE_SAMPLE=/path/x.kdenlive` prints what came across.
#[test]
fn a_named_real_project_reads() {
    let Ok(path) = std::env::var("HYPRCUT_KDENLIVE_SAMPLE") else { return };
    let bytes = std::fs::read(&path).expect("read the sample");
    let dir = std::path::Path::new(&path).parent().map(|d| d.to_string_lossy().into_owned());
    let (imported, report) = import_kdenlive(&bytes, &ImportOptions { base_dir: dir, ..Default::default() }).expect("the sample reads");
    for id in &imported.sequences {
        let s = imported.project.sequence(*id).expect("sequence");
        let clips: usize = s.all_tracks().map(|t| t.items.len()).sum();
        println!(
            "sequence {:?}: {} video, {} audio tracks, {clips} clips, {} markers",
            imported.project.item(*id).map(|i| &i.name),
            s.video_tracks.len(),
            s.audio_tracks.len(),
            s.markers.len()
        );
    }
    print!("{report}");
}
