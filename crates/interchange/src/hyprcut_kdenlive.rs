//! Hyprcut: Kdenlive projects (`.kdenlive`) read into the shared timeline model (Jesper Makes fork).
//!
//! Clean room (HYPRCUT.md rule 1): written from the file format only, as it stands in project
//! files Kdenlive saved (MLT XML: `profile`, `producer`/`chain`, `playlist` with `blank` and
//! `entry`, `tractor` with `track`). No Kdenlive, MLT or Shotcut source was read.
//!
//! What is read: every sequence (a tractor with `kdenlive:uuid`; in older files the one tractor
//! no other tractor uses), its video and audio tracks (Kdenlive keeps each track as a tractor of
//! two playlists, or as a bare playlist in older files), clips with their in and out points,
//! constant speed and reverse (`timewarp`), clip volume (`volume` filter, first level), audio and
//! video fades, the same-track mixes (two clips that overlap on one track become a dissolve at the
//! cut), AV links (the `AVSplit` groups), colour clips, guides (sequence markers), bin clip markers,
//! track names, hidden and locked tracks, and nested sequences.
//!
//! What is reported instead of carried: titles and other generated clips (left as gaps), clip
//! effects other than volume and fades (by name), keyframed volume beyond its first level,
//! transitions between tracks, subtitles, proxies (the original file is used).
//!
//! craft-libs candidate (AGENTS.md rule 9): this module writes only `craft_timeline::interchange`
//! types and depends on nothing in FilmCraft but [`crate::Report`]; it can move beside
//! `craft_timeline::otio` as `craft_timeline::kdenlive` with its tests.

use std::collections::{BTreeMap, HashMap, HashSet};

use craft_timeline::interchange as shared;
use craft_timeline::{FrameRate, Tick};

use crate::{Error, Report};

/// Largest document read (a long film's project is a few MiB).
pub const MAX_DOCUMENT_BYTES: usize = 256 * 1024 * 1024;
/// Frames beyond this (about 11 years at 30 fps) are clamped: a hostile time can't overflow.
const MAX_FRAMES: i64 = 10_000_000_000;
/// Tracks per sequence and entries per playlist kept; beyond is reported.
const MAX_TRACKS: usize = 256;
const MAX_ENTRIES: usize = 200_000;
/// Nested sequences followed before the rest is treated as a gap.
const MAX_NEST: usize = 32;

/// The name the report and the menu use.
pub const NAME: &str = "Kdenlive project";

/// Whether the bytes look like a Kdenlive project (MLT XML).
pub fn sniff(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(bytes.get(..bytes.len().min(4096)).unwrap_or_default());
    head.trim_start_matches('\u{feff}').trim_start().starts_with('<') && head.contains("<mlt")
}

// ------------------------------------------------------------------ the document

#[derive(Default, Clone)]
struct Props(HashMap<String, String>);

impl Props {
    fn of(node: roxmltree::Node) -> Props {
        let mut map = HashMap::new();
        for p in node.children().filter(|c| c.has_tag_name("property")) {
            if let Some(name) = p.attribute("name") {
                map.insert(name.to_string(), p.text().unwrap_or_default().to_string());
            }
        }
        Props(map)
    }
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str).filter(|v| !v.is_empty())
    }
    fn is(&self, key: &str, value: &str) -> bool {
        self.get(key) == Some(value)
    }
}

#[derive(Clone)]
struct Filter {
    props: Props,
    inp: Option<String>,
    out: Option<String>,
}

impl Filter {
    fn of(node: roxmltree::Node) -> Filter {
        Filter { props: Props::of(node), inp: node.attribute("in").map(str::to_string), out: node.attribute("out").map(str::to_string) }
    }
    /// Kdenlive's name for the effect, else MLT's.
    fn kind(&self) -> &str {
        self.props.get("kdenlive_id").or_else(|| self.props.get("mlt_service")).unwrap_or("")
    }
    /// Filters Kdenlive adds itself (track meters, the track's volume and pan).
    fn internal(&self) -> bool {
        self.props.get("internal_added").is_some() || self.props.is("disable", "1")
    }
}

enum Slot {
    Blank(i64),
    Entry { producer: String, inp: Option<String>, out: Option<String>, filters: Vec<Filter> },
}

struct TrackRef {
    producer: String,
    hide: Option<String>,
}

struct Tractor {
    id: String,
    props: Props,
    tracks: Vec<TrackRef>,
    transitions: Vec<Filter>,
}

struct Doc {
    rate: FrameRate,
    width: u32,
    height: u32,
    root: Option<String>,
    producers: HashMap<String, Props>,
    playlists: HashMap<String, (Props, Vec<Slot>)>,
    tractors: Vec<Tractor>,
    /// `main_bin`'s properties (document properties, old guides).
    bin: Props,
}

fn parse_doc(text: &str, report: &mut Report) -> Result<Doc, Error> {
    let opts = roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: 50_000_000, ..Default::default() };
    let xml = roxmltree::Document::parse_with_options(text, opts).map_err(|e| Error::Parse { format: NAME, message: e.to_string() })?;
    let mlt = xml.root_element();
    if !mlt.has_tag_name("mlt") {
        return Err(Error::Parse { format: NAME, message: "not an MLT document (no <mlt> root)".into() });
    }
    let mut doc = Doc {
        rate: FrameRate::FPS_25,
        width: 1920,
        height: 1080,
        root: mlt.attribute("root").map(str::to_string),
        producers: HashMap::new(),
        playlists: HashMap::new(),
        tractors: Vec::new(),
        bin: Props::default(),
    };
    for node in mlt.children().filter(roxmltree::Node::is_element) {
        match node.tag_name().name() {
            "profile" => read_profile(&mut doc, node),
            "producer" | "chain" => {
                if let Some(id) = node.attribute("id") {
                    doc.producers.insert(id.to_string(), Props::of(node));
                }
            }
            "playlist" => read_playlist(&mut doc, node, report),
            "tractor" => read_tractor(&mut doc, node),
            _ => {}
        }
    }
    Ok(doc)
}

fn read_profile(doc: &mut Doc, node: roxmltree::Node) {
    let int = |k: &str| node.attribute(k).and_then(|v| v.trim().parse::<i64>().ok());
    if let (Some(num), Some(den)) = (int("frame_rate_num"), int("frame_rate_den"))
        && num > 0
        && den > 0
        && num / den <= 1000
    {
        doc.rate = FrameRate::new(num, den);
    }
    if let Some(w) = int("width").filter(|w| (16..=16_384).contains(w)) {
        doc.width = w as u32;
    }
    if let Some(h) = int("height").filter(|h| (16..=16_384).contains(h)) {
        doc.height = h as u32;
    }
}

fn read_playlist(doc: &mut Doc, node: roxmltree::Node, report: &mut Report) {
    let Some(id) = node.attribute("id") else { return };
    let props = Props::of(node);
    if id == "main_bin" {
        doc.bin = props;
        return;
    }
    let mut slots = Vec::new();
    for child in node.children().filter(roxmltree::Node::is_element) {
        if slots.len() >= MAX_ENTRIES {
            report.warn(format!("{NAME}: a track holds more than {MAX_ENTRIES} clips; the rest did not come across"));
            break;
        }
        match child.tag_name().name() {
            "blank" => slots.push(Slot::Blank(child.attribute("length").and_then(|l| mlt_frames(l, doc.rate)).unwrap_or(0))),
            "entry" => {
                let Some(producer) = child.attribute("producer") else { continue };
                slots.push(Slot::Entry {
                    producer: producer.to_string(),
                    inp: child.attribute("in").map(str::to_string),
                    out: child.attribute("out").map(str::to_string),
                    filters: child.children().filter(|c| c.has_tag_name("filter")).map(Filter::of).collect(),
                });
            }
            _ => {}
        }
    }
    doc.playlists.insert(id.to_string(), (props, slots));
}

fn read_tractor(doc: &mut Doc, node: roxmltree::Node) {
    let Some(id) = node.attribute("id") else { return };
    let tracks = node
        .children()
        .filter(|c| c.has_tag_name("track"))
        .filter_map(|t| Some(TrackRef { producer: t.attribute("producer")?.to_string(), hide: t.attribute("hide").map(str::to_string) }))
        .collect();
    let transitions = node.children().filter(|c| c.has_tag_name("transition")).map(Filter::of).collect();
    doc.tractors.push(Tractor { id: id.to_string(), props: Props::of(node), tracks, transitions });
}

/// An MLT time as frames: a frame count, `HH:MM:SS.mmm` (clock) or `HH:MM:SS:FF` (timecode).
fn mlt_frames(value: &str, rate: FrameRate) -> Option<i64> {
    let v = value.trim();
    if let Ok(n) = v.parse::<i64>() {
        return Some(n.clamp(-MAX_FRAMES, MAX_FRAMES));
    }
    let parts: Vec<&str> = v.split(':').collect();
    if parts.len() < 2 || parts.len() > 4 {
        return None;
    }
    let fps = rate.num as f64 / rate.den.max(1) as f64;
    let nums: Vec<f64> = parts.iter().map(|p| p.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)).collect::<Option<_>>()?;
    let total = if let [h, m, s, ff] = nums.as_slice() {
        // HH:MM:SS:FF, counted at the whole rate (non-drop)
        (h * 3600.0 + m * 60.0 + s) * fps.round() + ff
    } else {
        nums.iter().fold(0.0, |acc, n| acc * 60.0 + n) * fps
    };
    total.is_finite().then(|| (total.round() as i64).clamp(-MAX_FRAMES, MAX_FRAMES))
}

// ------------------------------------------------------------------ building the shared project

struct Build<'a> {
    doc: &'a Doc,
    base_dir: Option<&'a str>,
    project: shared::Project,
    /// Media key (resolved path or colour) → item.
    media: HashMap<String, shared::ItemId>,
    /// Sequence tractor id → its item.
    sequences: HashMap<String, shared::ItemId>,
    report: &'a mut Report,
}

fn tractor<'d>(doc: &'d Doc, id: &str) -> Option<&'d Tractor> {
    doc.tractors.iter().find(|t| t.id == id)
}

/// The tractors that are sequences: those with a `kdenlive:uuid` (Kdenlive 23.04 and later), else
/// the ones no other tractor uses (older files keep one timeline).
fn sequence_tractors(doc: &Doc) -> Vec<&Tractor> {
    let uuid: Vec<&Tractor> = doc.tractors.iter().filter(|t| t.props.get("kdenlive:uuid").is_some() && !t.tracks.is_empty()).collect();
    if !uuid.is_empty() {
        return uuid;
    }
    let used: HashSet<&str> = doc.tractors.iter().flat_map(|t| t.tracks.iter().map(|r| r.producer.as_str())).collect();
    doc.tractors.iter().filter(|t| !used.contains(t.id.as_str()) && !t.tracks.is_empty()).collect()
}

/// Import a Kdenlive project's text into the shared model.
pub fn read(text: &str, base_dir: Option<&str>, name: Option<&str>, report: &mut Report) -> Result<craft_timeline::Imported, Error> {
    if text.len() > MAX_DOCUMENT_BYTES {
        return Err(Error::Parse { format: NAME, message: format!("larger than {} MiB", MAX_DOCUMENT_BYTES >> 20) });
    }
    let doc = parse_doc(text, report)?;
    let seqs = sequence_tractors(&doc);
    if seqs.is_empty() {
        return Err(Error::Empty);
    }
    let mut b = Build {
        doc: &doc,
        base_dir,
        project: shared::Project::new(name.unwrap_or("Kdenlive project")),
        media: HashMap::new(),
        sequences: HashMap::new(),
        report,
    };
    let settings = shared::SequenceSettings { width: doc.width, height: doc.height, frame_rate: doc.rate, ..Default::default() };
    for t in &seqs {
        let label = t.props.get("kdenlive:clipname").map(str::to_string).unwrap_or_else(|| b.project.name.clone());
        let id = b.project.add_item(&label, shared::Label::Iris, shared::ItemKind::Sequence(Box::new(shared::Sequence::new(settings.clone()))), None);
        b.sequences.insert(t.id.clone(), id);
    }
    let mut nested: HashSet<shared::ItemId> = HashSet::new();
    for t in &seqs {
        let seq = fill_sequence(&mut b, t, settings.clone(), &mut nested);
        if let Some(item) = b.sequences.get(&t.id).and_then(|id| b.project.items.get_mut(id)) {
            item.kind = shared::ItemKind::Sequence(Box::new(seq));
        }
    }
    report_document_level(&mut b);
    // the active sequence first, then the others no sequence uses
    let active = doc.bin.get("kdenlive:docproperties.activetimeline").or_else(|| doc.bin.get("kdenlive:docproperties.activeTimeline"));
    let mut top: Vec<shared::ItemId> = seqs.iter().filter_map(|t| b.sequences.get(&t.id).copied()).filter(|id| !nested.contains(id)).collect();
    if let Some(first) = active.and_then(|a| b.sequences.get(a).copied())
        && let Some(at) = top.iter().position(|i| *i == first)
    {
        top.remove(at);
        top.insert(0, first);
    }
    if top.is_empty() {
        top = seqs.iter().filter_map(|t| b.sequences.get(&t.id).copied()).take(1).collect();
    }
    Ok(craft_timeline::Imported { project: b.project, sequences: top })
}

fn report_document_level(b: &mut Build) {
    let doc = b.doc;
    if doc.producers.values().any(|p| p.get("kdenlive:proxy").is_some_and(|v| v != "-")) {
        b.report.info(format!("{NAME}: proxy clips were replaced by their original files"));
    }
}

/// One track of a sequence: its kind, name, state and slots (one list per playlist).
struct TrackSrc<'a> {
    audio: bool,
    name: Option<&'a str>,
    hidden: bool,
    locked: bool,
    lists: Vec<&'a [Slot]>,
    mixes: Vec<&'a Filter>,
}

fn track_sources<'d>(doc: &'d Doc, t: &'d Tractor) -> Vec<TrackSrc<'d>> {
    let mut out = Vec::new();
    for r in &t.tracks {
        let hide_both = r.hide.as_deref() == Some("both");
        if let Some((props, slots)) = doc.playlists.get(&r.producer) {
            if props.is("kdenlive:playlistid", "black_track") || r.producer == "black_track" {
                continue;
            }
            out.push(TrackSrc {
                audio: props.is("kdenlive:audio_track", "1") || r.hide.as_deref() == Some("video"),
                name: props.get("kdenlive:track_name"),
                hidden: hide_both,
                locked: props.is("kdenlive:locked_track", "1"),
                lists: vec![slots.as_slice()],
                mixes: Vec::new(),
            });
        } else if let Some(inner) = tractor(doc, &r.producer).filter(|i| i.props.get("kdenlive:uuid").is_none()) {
            let lists: Vec<&[Slot]> = inner.tracks.iter().filter_map(|ir| doc.playlists.get(&ir.producer)).map(|(_, s)| s.as_slice()).collect();
            let first = inner.tracks.first().and_then(|ir| doc.playlists.get(&ir.producer)).map(|(p, _)| p);
            out.push(TrackSrc {
                audio: inner.props.is("kdenlive:audio_track", "1")
                    || first.is_some_and(|p| p.is("kdenlive:audio_track", "1"))
                    || inner.tracks.iter().any(|ir| ir.hide.as_deref() == Some("video")),
                name: inner.props.get("kdenlive:track_name"),
                hidden: hide_both,
                locked: inner.props.is("kdenlive:locked_track", "1"),
                lists,
                mixes: inner.transitions.iter().collect(),
            });
        }
    }
    out
}

fn fill_sequence(b: &mut Build, t: &Tractor, settings: shared::SequenceSettings, nested: &mut HashSet<shared::ItemId>) -> shared::Sequence {
    let mut seq = shared::Sequence::new(settings);
    let sources = track_sources(b.doc, t);
    if sources.len() > MAX_TRACKS {
        b.report.warn(format!("{NAME}: more than {MAX_TRACKS} tracks; the rest did not come across"));
    }
    // Kdenlive's file runs bottom to top: audio tracks from the lowest (the last shown) up, then
    // video from V1. Index in the file (black track left out) → clip ids at each start frame, for
    // the AV links.
    let mut at_frame: HashMap<(usize, i64), shared::ClipId> = HashMap::new();
    let mut audio = Vec::new();
    for (index, src) in sources.iter().take(MAX_TRACKS).enumerate() {
        let kind = if src.audio { shared::TrackKind::Audio } else { shared::TrackKind::Video };
        let id = shared::TrackId(b.project.alloc_id());
        let mut track = shared::Track::new(id, kind, String::new());
        track.enabled = !src.hidden;
        track.locked = src.locked;
        let clips = lay_track(b, src, &mut track, nested);
        for (frame, clip) in clips {
            at_frame.insert((index, frame), clip);
        }
        if let Some(n) = src.name {
            track.name = n.to_string();
        }
        if src.audio {
            audio.push(track);
        } else {
            seq.video_tracks.push(track);
        }
    }
    audio.reverse();
    seq.audio_tracks = audio;
    name_tracks(&mut seq);
    link_av_groups(b, t, &at_frame, &mut seq);
    seq.markers = guides(b, t);
    report_sequence_level(b, t);
    seq
}

fn name_tracks(seq: &mut shared::Sequence) {
    for (i, t) in seq.video_tracks.iter_mut().enumerate() {
        if t.name.is_empty() {
            t.name = format!("V{}", i + 1);
        }
    }
    for (i, t) in seq.audio_tracks.iter_mut().enumerate() {
        if t.name.is_empty() {
            t.name = format!("A{}", i + 1);
        }
    }
}

fn report_sequence_level(b: &mut Build, t: &Tractor) {
    let between = t.transitions.iter().filter(|f| !f.props.is("always_active", "1") && !f.internal()).count();
    if between > 0 {
        b.report.push_n(crate::Level::Warning, format!("{NAME}: a transition between two tracks did not come across"), between as u32);
    }
    if t.props.get("kdenlive:sequenceproperties.subtitlesList").is_some_and(|s| s.contains("\"file\"")) {
        b.report.warn(format!("{NAME}: subtitles did not come across; import the subtitle file as captions"));
    }
}

/// A clip laid from one entry, before same-track mixes are resolved.
struct Laid {
    clip: shared::TrackItem,
    /// Fades as (frames at the start, frames at the end).
    fades: (i64, i64),
}

fn lay_track(b: &mut Build, src: &TrackSrc, track: &mut shared::Track, nested: &mut HashSet<shared::ItemId>) -> Vec<(i64, shared::ClipId)> {
    let rate = b.doc.rate;
    let mut laid: Vec<(i64, Laid)> = Vec::new();
    for list in &src.lists {
        let mut pos = 0i64;
        for slot in list.iter() {
            match slot {
                Slot::Blank(n) => pos = pos.saturating_add((*n).max(0)).min(MAX_FRAMES),
                Slot::Entry { producer, inp, out, filters } => {
                    let inf = inp.as_deref().and_then(|v| mlt_frames(v, rate)).unwrap_or(0).max(0);
                    let outf = out.as_deref().and_then(|v| mlt_frames(v, rate)).unwrap_or(inf).max(inf);
                    let len = (outf - inf).saturating_add(1);
                    if let Some(l) = clip_for(b, producer, inf, len, filters, pos, src.audio, nested) {
                        laid.push((pos, l));
                    }
                    pos = pos.saturating_add(len).min(MAX_FRAMES);
                }
            }
        }
    }
    laid.sort_by_key(|(p, _)| *p);
    resolve_mixes(b, src, laid, track)
}

/// The media item an entry's producer shows, and the speed it plays at.
enum Source {
    Item(shared::ItemId, f64),
    Gap,
}

#[allow(clippy::too_many_arguments)]
fn clip_for(
    b: &mut Build,
    producer: &str,
    inf: i64,
    len: i64,
    filters: &[Filter],
    pos: i64,
    audio: bool,
    nested: &mut HashSet<shared::ItemId>,
) -> Option<Laid> {
    let rate = b.doc.rate;
    let (item, speed) = match source_of(b, producer, nested) {
        Source::Item(i, s) => (i, s),
        Source::Gap => return None,
    };
    let reverse = speed < 0.0;
    let speed = if speed.abs() > 1e-6 { speed.abs() } else { 1.0 };
    let name = b.project.items.get(&item).map(|i| i.name.clone()).unwrap_or_default();
    let source_in = Tick::from_seconds_f64(inf as f64 * rate.den as f64 / rate.num.max(1) as f64 * speed);
    let mut clip = shared::TrackItem {
        id: shared::ClipId(b.project.alloc_id()),
        item,
        name,
        label: shared::Label::Iris,
        start: rate.tick_of(pos),
        duration: rate.tick_of(len),
        source_in,
        speed,
        reverse,
        enabled: true,
        link: None,
        group: None,
        effects: Vec::new(),
        markers: Vec::new(),
        gain_db: 0.0,
        frame_hold: None,
        scale_to_frame: false,
        source_channels: Vec::new(),
        ext: None,
    };
    if reverse {
        b.report.info(format!("{NAME}: a reversed clip's in point is approximate"));
    }
    let fades = read_filters(b, filters, inf, len, audio, &mut clip);
    Some(Laid { clip, fades })
}

/// Volume, fades and the effects that did not come across.
fn read_filters(b: &mut Build, filters: &[Filter], inf: i64, len: i64, audio: bool, clip: &mut shared::TrackItem) -> (i64, i64) {
    let rate = b.doc.rate;
    let mut fades = (0i64, 0i64);
    let span = |f: &Filter| -> Option<i64> {
        let i = f.inp.as_deref().and_then(|v| mlt_frames(v, rate));
        let o = f.out.as_deref().and_then(|v| mlt_frames(v, rate));
        match (i, o) {
            (Some(i), Some(o)) => Some((o - i).saturating_add(1)),
            (None, Some(o)) => Some((o - inf).saturating_add(1)),
            _ => None,
        }
    };
    for f in filters.iter().filter(|f| !f.internal()) {
        match f.kind() {
            "volume" => clip.gain_db = volume_db(b, f),
            "fadein" | "fade_from_black" | "fadeIn" => fades.0 = span(f).unwrap_or(0).clamp(0, len),
            "fadeout" | "fade_to_black" | "fadeOut" => fades.1 = span(f).unwrap_or(0).clamp(0, len),
            "" => {}
            other => {
                let what = effect_words(other, audio);
                b.report.warn(format!("{NAME}: clip effect \"{what}\" did not come across"));
            }
        }
    }
    fades
}

/// The effect as a person knows it, for the report.
fn effect_words(kind: &str, audio: bool) -> String {
    let words = match kind {
        "qtblend" | "affine" | "transform" | "composite" => "position and zoom",
        "lift_gamma_gain" | "avfilter.colorlevels" | "frei0r.colgate" | "lumaliftgaingamma" => "colour correction",
        "avfilter.lut3d" | "lut3d" => "LUT",
        "crop" | "qtcrop" => "crop",
        "speed" => "speed ramp",
        "panner" => "pan",
        _ if audio => kind,
        _ => kind,
    };
    if words == kind { kind.to_string() } else { format!("{words} ({kind})") }
}

/// A `volume` filter's level in dB: its first value when keyframed (reported).
fn volume_db(b: &mut Build, f: &Filter) -> f64 {
    if let Some(level) = f.props.get("level") {
        let values: Vec<f64> = level
            .split(';')
            .filter_map(|kf| kf.rsplit('=').next())
            .filter_map(|v| v.trim().trim_end_matches("dB").trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect();
        if values.windows(2).any(|w| (w[0] - w[1]).abs() > 0.01) {
            b.report.warn(format!("{NAME}: keyframed clip volume came across as its first level"));
        }
        return values.first().copied().unwrap_or(0.0).clamp(-96.0, 24.0);
    }
    if let Some(gain) = f.props.get("gain").and_then(|g| g.trim().parse::<f64>().ok()).filter(|g| g.is_finite() && *g > 0.0) {
        return (20.0 * gain.log10()).clamp(-96.0, 24.0);
    }
    0.0
}

fn source_of(b: &mut Build, producer: &str, nested: &mut HashSet<shared::ItemId>) -> Source {
    if let Some(seq) = b.sequences.get(producer).copied() {
        if nested.len() >= MAX_NEST && !nested.contains(&seq) {
            b.report.warn(format!("{NAME}: sequences nested deeper than {MAX_NEST} are gaps"));
            return Source::Gap;
        }
        nested.insert(seq);
        return Source::Item(seq, 1.0);
    }
    let Some(props) = b.doc.producers.get(producer) else {
        // a bare playlist or a track tractor used as a clip: Kdenlive does not write those
        b.report.warn(format!("{NAME}: a clip that uses \"{producer}\" did not come across"));
        return Source::Gap;
    };
    let props = props.clone();
    let service = props.get("mlt_service").unwrap_or("");
    match service {
        "kdenlivetitle" | "qtext" | "glaxnimate" | "qml" | "kdenlivetitle.qml" => {
            let name = props.get("kdenlive:clipname").unwrap_or("title");
            b.report.warn(format!("{NAME}: title \"{name}\" did not come across; its place is a gap"));
            Source::Gap
        }
        "color" | "colour" => Source::Item(color_item(b, &props), 1.0),
        "timewarp" => {
            let speed = props.get("warp_speed").and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| s.is_finite()).unwrap_or(1.0).clamp(-100.0, 100.0);
            let resource =
                props.get("warp_resource").map(str::to_string).or_else(|| props.get("resource").and_then(|r| r.split_once(':')).map(|(_, p)| p.to_string()));
            match resource {
                Some(r) => Source::Item(file_item(b, &r, &props), speed),
                None => Source::Gap,
            }
        }
        _ => match props.get("kdenlive:originalurl").or_else(|| props.get("resource")).map(str::to_string) {
            Some(r) if !r.starts_with('<') => Source::Item(file_item(b, &r, &props), 1.0),
            _ => {
                b.report.warn(format!("{NAME}: a generated clip ({service}) did not come across"));
                Source::Gap
            }
        },
    }
}

fn resolve(b: &Build, resource: &str) -> String {
    let base = b.doc.root.as_deref().or(b.base_dir);
    let abs = resource.starts_with('/') || resource.starts_with('\\') || resource.get(1..3) == Some(":\\") || resource.get(1..3) == Some(":/");
    match base {
        Some(dir) if !abs && !resource.contains("://") => format!("{}/{}", dir.trim_end_matches('/'), resource.trim_start_matches("./")),
        _ => resource.to_string(),
    }
}

fn file_item(b: &mut Build, resource: &str, props: &Props) -> shared::ItemId {
    let path = resolve(b, resource);
    if let Some(id) = b.media.get(&path) {
        return *id;
    }
    let file = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
    let name = props.get("kdenlive:clipname").map(str::to_string).unwrap_or(file);
    let info = media_info(b, &name, &path, props);
    let markers = clip_markers(b, props);
    let clip = shared::MediaClip { media: shared::MediaRef::File { path: path.clone() }, info, interpret_frame_rate: None, markers, offline: false };
    let id = b.project.add_item(&name, shared::Label::Iris, shared::ItemKind::Media(Box::new(clip)), None);
    b.media.insert(path, id);
    id
}

const STILL_EXT: [&str; 9] = ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "exr", "gif"];
const AUDIO_EXT: [&str; 7] = ["wav", "mp3", "flac", "ogg", "m4a", "aac", "opus"];

fn media_info(b: &Build, name: &str, path: &str, props: &Props) -> shared::MediaInfo {
    let rate = b.doc.rate;
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let service = props.get("mlt_service").unwrap_or("");
    let still = matches!(service, "qimage" | "pixbuf") || STILL_EXT.contains(&ext.as_str());
    let audio_only = props.is("video_index", "-1") || props.is("kdenlive:clip_type", "1") || AUDIO_EXT.contains(&ext.as_str());
    let video_only = props.is("audio_index", "-1") || props.is("kdenlive:clip_type", "2") || still;
    let kind = if still {
        shared::MediaKind::Still
    } else if audio_only {
        shared::MediaKind::AudioOnly
    } else {
        shared::MediaKind::Movie
    };
    let dim = |k: &str, d: u32| props.get(k).and_then(|v| v.parse::<u32>().ok()).filter(|v| (1..=16_384).contains(v)).unwrap_or(d);
    let length = props.get("length").and_then(|l| mlt_frames(l, rate)).unwrap_or(0).max(0);
    shared::MediaInfo {
        name: name.to_string(),
        kind,
        duration: rate.tick_of(length),
        video: (!audio_only).then(|| shared::VideoStreamInfo {
            width: dim("meta.media.width", b.doc.width),
            height: dim("meta.media.height", b.doc.height),
            frame_rate: rate,
            par: (1, 1),
        }),
        audio_streams: if video_only { Vec::new() } else { vec![shared::AudioStreamInfo { sample_rate: 48_000, channels: 2, bits_per_sample: None }] },
        start_timecode: None,
    }
}

fn color_item(b: &mut Build, props: &Props) -> shared::ItemId {
    let resource = props.get("resource").unwrap_or("0x000000ff").to_string();
    if let Some(id) = b.media.get(&format!("color:{resource}")) {
        return *id;
    }
    let color = parse_color(&resource).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let name = props.get("kdenlive:clipname").unwrap_or("Color").to_string();
    let length = props.get("length").and_then(|l| mlt_frames(l, b.doc.rate)).unwrap_or(0).max(0);
    let info = shared::MediaInfo {
        name: name.clone(),
        kind: shared::MediaKind::Synthetic,
        duration: b.doc.rate.tick_of(length),
        video: Some(shared::VideoStreamInfo { width: b.doc.width, height: b.doc.height, frame_rate: b.doc.rate, par: (1, 1) }),
        audio_streams: Vec::new(),
        start_timecode: None,
    };
    let clip = shared::MediaClip {
        media: shared::MediaRef::Generator(shared::Generator::ColorMatte { color }),
        info,
        interpret_frame_rate: None,
        markers: Vec::new(),
        offline: false,
    };
    let id = b.project.add_item(&name, shared::Label::Iris, shared::ItemKind::Media(Box::new(clip)), None);
    b.media.insert(format!("color:{resource}"), id);
    id
}

/// `0xRRGGBBAA`, `#RRGGBB` or `#AARRGGBB` → RGBA 0..=1.
fn parse_color(s: &str) -> Option<[f32; 4]> {
    let s = s.trim();
    let (hex, argb) = match s.strip_prefix("0x") {
        Some(h) => (h, false),
        None => {
            let h = s.strip_prefix('#')?;
            (h, h.len() == 8)
        }
    };
    let v = u32::from_str_radix(hex, 16).ok()?;
    let byte = |shift: u32| ((v >> shift) & 0xff) as f32 / 255.0;
    match (hex.len(), argb) {
        (6, _) => Some([byte(16), byte(8), byte(0), 1.0]),
        (8, false) => Some([byte(24), byte(16), byte(8), byte(0)]),
        (8, true) => Some([byte(16), byte(8), byte(0), byte(24)]),
        _ => None,
    }
}

// ------------------------------------------------------------------ mixes, fades, links, markers

fn transition(b: &mut Build, audio: bool, start: Tick, duration: Tick, from: Option<shared::ClipId>, to: Option<shared::ClipId>) -> shared::Transition {
    let align = match (from, to) {
        (None, Some(_)) => shared::TransitionAlign::StartAtCut,
        (Some(_), None) => shared::TransitionAlign::EndAtCut,
        _ => shared::TransitionAlign::CenterAtCut,
    };
    shared::Transition {
        id: shared::TransitionId(b.project.alloc_id()),
        effect: shared::EffectInstance {
            effect: if audio { "constant_power" } else { "cross_dissolve" }.into(),
            enabled: true,
            params: BTreeMap::new(),
            ext: None,
        },
        start,
        duration,
        from,
        to,
        align,
        reverse: false,
        ext: None,
    }
}

/// Lay the clips of one track; two that overlap (a Kdenlive mix) are cut at the mix's cut point
/// and joined by a dissolve. Returns (start frame, clip) for the AV links.
fn resolve_mixes(b: &mut Build, src: &TrackSrc, laid: Vec<(i64, Laid)>, track: &mut shared::Track) -> Vec<(i64, shared::ClipId)> {
    let rate = b.doc.rate;
    let mut placed: Vec<(i64, i64, Laid)> = Vec::new(); // (start frame, end frame, clip)
    let mut starts = Vec::new();
    for (pos, l) in laid {
        let len = rate.frame_at(l.clip.duration);
        starts.push((pos, l.clip.id));
        let mut l = l;
        let mut pos = pos;
        if let Some((pstart, pend, prev)) = placed.last_mut()
            && pos < *pend
        {
            if pos + len <= *pend || pos <= *pstart {
                b.report.warn(format!("{NAME}: a clip hidden under another on the same track did not come across"));
                continue;
            }
            let cut = mix_cut(src, pos, *pend, rate);
            let overlap = (*pend - pos).max(1);
            prev.clip.duration = rate.tick_of(cut - *pstart);
            *pend = cut;
            let shift = cut - pos;
            l.clip.source_in += Tick::from_seconds_f64(shift as f64 * rate.den as f64 / rate.num.max(1) as f64 * l.clip.speed);
            l.clip.start = rate.tick_of(cut);
            l.clip.duration = rate.tick_of(len - shift);
            let t = transition(b, src.audio, rate.tick_of(pos), rate.tick_of(overlap), Some(prev.clip.id), Some(l.clip.id));
            track.transitions.push(t);
            pos = cut;
        }
        placed.push((pos, pos + rate.frame_at(l.clip.duration), l));
    }
    for (pos, end, l) in placed {
        let (fade_in, fade_out) = l.fades;
        if fade_in > 0 {
            let t = transition(b, src.audio, rate.tick_of(pos), rate.tick_of(fade_in.min(end - pos)), None, Some(l.clip.id));
            track.transitions.push(t);
        }
        if fade_out > 0 {
            let d = fade_out.min(end - pos);
            let t = transition(b, src.audio, rate.tick_of(end - d), rate.tick_of(d), Some(l.clip.id), None);
            track.transitions.push(t);
        }
        track.items.push(l.clip);
    }
    starts
}

/// Where a mix that runs from `start` to `end` (frames) cuts: the `kdenlive:mixcut` of the mix
/// transition at that place, else its middle.
fn mix_cut(src: &TrackSrc, start: i64, end: i64, rate: FrameRate) -> i64 {
    for m in &src.mixes {
        let i = m.inp.as_deref().and_then(|v| mlt_frames(v, rate));
        if i.is_some_and(|i| (i - start).abs() <= 1)
            && let Some(cut) = m.props.get("kdenlive:mixcut").and_then(|c| c.trim().parse::<i64>().ok())
        {
            return (start + cut).clamp(start + 1, end - 1).max(start);
        }
    }
    start + (end - start) / 2
}

fn link_av_groups(b: &mut Build, t: &Tractor, at: &HashMap<(usize, i64), shared::ClipId>, seq: &mut shared::Sequence) {
    let Some(json) = t.props.get("kdenlive:sequenceproperties.groups").or_else(|| b.doc.bin.get("kdenlive:docproperties.groups")) else { return };
    let Ok(groups) = serde_json::from_str::<serde_json::Value>(json) else { return };
    let mut pairs: Vec<Vec<shared::ClipId>> = Vec::new();
    collect_groups(&groups, at, &mut pairs, 0);
    for clips in pairs {
        let link = b.project.alloc_id();
        for track in seq.video_tracks.iter_mut().chain(seq.audio_tracks.iter_mut()) {
            for item in track.items.iter_mut().filter(|i| clips.contains(&i.id)) {
                item.link = Some(link);
            }
        }
    }
}

fn collect_groups(v: &serde_json::Value, at: &HashMap<(usize, i64), shared::ClipId>, out: &mut Vec<Vec<shared::ClipId>>, depth: usize) {
    if depth > 16 {
        return;
    }
    let Some(list) = v.as_array() else { return };
    for g in list {
        let children = g.get("children").and_then(serde_json::Value::as_array);
        if g.get("type").and_then(serde_json::Value::as_str) == Some("AVSplit") {
            let clips: Vec<shared::ClipId> = children
                .into_iter()
                .flatten()
                .filter_map(|c| c.get("data").and_then(serde_json::Value::as_str))
                .filter_map(|d| {
                    let mut parts = d.split(':');
                    let track = parts.next()?.parse::<usize>().ok()?;
                    let pos = parts.next()?.parse::<i64>().ok()?;
                    at.get(&(track, pos)).copied()
                })
                .collect();
            if clips.len() > 1 {
                out.push(clips);
            }
        } else if let Some(c) = g.get("children") {
            collect_groups(c, at, out, depth + 1);
        }
    }
}

fn marker(b: &mut Build, frame: i64, duration: i64, comment: &str) -> shared::Marker {
    let rate = b.doc.rate;
    let (name, comment) = match comment.split_once(" | ") {
        Some((n, c)) => (n.to_string(), c.to_string()),
        None => (comment.to_string(), String::new()),
    };
    shared::Marker {
        id: shared::MarkerId(b.project.alloc_id()),
        start: rate.tick_of(frame.clamp(0, MAX_FRAMES)),
        duration: rate.tick_of(duration.clamp(0, MAX_FRAMES)),
        name,
        comment,
        kind: shared::MarkerKind::Comment,
        color: shared::Label::Green,
        url: String::new(),
        author: String::new(),
        ext: None,
    }
}

/// Markers from Kdenlive's JSON list (`pos` in frames, or `time` in seconds in older files).
fn json_markers(b: &mut Build, json: &str) -> Vec<shared::Marker> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let fps = b.doc.rate.num as f64 / b.doc.rate.den.max(1) as f64;
    let mut out = Vec::new();
    for g in list.iter().take(100_000) {
        let frame =
            g.get("pos").and_then(serde_json::Value::as_i64).or_else(|| g.get("time").and_then(serde_json::Value::as_f64).map(|t| (t * fps).round() as i64));
        let Some(frame) = frame else { continue };
        let duration = g.get("duration").and_then(serde_json::Value::as_i64).unwrap_or(0);
        let comment = g.get("comment").and_then(serde_json::Value::as_str).unwrap_or("");
        out.push(marker(b, frame, duration, comment));
    }
    out
}

fn guides(b: &mut Build, t: &Tractor) -> Vec<shared::Marker> {
    let json = t.props.get("kdenlive:sequenceproperties.guides").or_else(|| b.doc.bin.get("kdenlive:docproperties.guides")).map(str::to_string);
    json.map(|j| json_markers(b, &j)).unwrap_or_default()
}

fn clip_markers(b: &mut Build, props: &Props) -> Vec<shared::Marker> {
    props.get("kdenlive:markers").map(str::to_string).map(|j| json_markers(b, &j)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mlt_times_read_as_frames() {
        let r = FrameRate::FPS_25;
        assert_eq!(mlt_frames("00:00:17.440", r), Some(436));
        assert_eq!(mlt_frames("437", r), Some(437));
        assert_eq!(mlt_frames("00:00:01:05", r), Some(30));
        assert_eq!(mlt_frames("junk", r), None);
        assert_eq!(mlt_frames("99999999999999999:00:00.000", r), Some(MAX_FRAMES));
    }

    #[test]
    fn colours_read_in_both_spellings() {
        assert_eq!(parse_color("0xff0000ff"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(parse_color("#00ff00"), Some([0.0, 1.0, 0.0, 1.0]));
        assert_eq!(parse_color("nope"), None);
    }
}
