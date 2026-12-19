//! The sheet diff (Jesper Makes fork, AG-08, 19 Dec 2026): what changed between two cut sheets,
//! clip by clip, small enough for an agent's context.
//!
//! `hyprcut.sheet.diff {"from", "to"?, "full"?}` answers `{"diff": text, "empty": bool, "clips":
//! {...}, "markers": {...}, "changes": [...]}`. `from` and `to` are each a sequence (its id) or the
//! text of a cut sheet; `to` leaves out = the open sequence. So the two uses are one call:
//!
//! - two sequences (`{"from": 12, "to": 40}`), for the lessons loop: his cut against the agent's;
//! - before and after an agent turn: keep `hyprcut.sheet`'s text when the turn starts, then
//!   `{"from": that_text}`.
//!
//! **Matching.** A clip is the same clip when it has the same id (one sequence, before and after).
//! Clips left over are matched by file and source in on the same kind of track (a copied sequence
//! gives every clip a new id), then by file with an overlapping source range (a trim moves the
//! source in). What is still left over was added or removed. Markers: same id, then same name and
//! comment.
//!
//! **Compact.** One line per changed, added or removed clip; the text after `#` says what changed.
//! Clips that only moved, all by the same amount and next to each other on a track, fold into one
//! `=` line (a ripple delete of a 2,000-clip film is a few lines, not a thousand); `"full": true`
//! lists them one by one. Clips that did not change are counted, not listed. Only the files the
//! listed lines name get a key, numbered for this diff alone.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use serde_json::{Value, json};

use super::{ClipRow, MarkerRow, Sheet, Timecode, common_root, fmt3, parse, quote, render_of};
use crate::commands::{CommandSpec, bad, bool_p};
use crate::{Result, Session};

const DIFF: &str = "hyprcut.sheet.diff";

pub(super) fn spec() -> CommandSpec {
    CommandSpec {
        id: DIFF,
        label: "Cut Sheet Diff",
        menu: &[],
        shortcut: None,
        params: r#"{"from":int|str (a sequence id or a cut sheet's text),"to":int|str? (default: the open sequence),"full":bool? (list moved clips one by one)}"#,
        enabled: |_| Ok(()),
        run: diff_cmd,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }
}

fn diff_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let from = side(s, p.get("from"), "from")?;
    let to = side(s, p.get("to"), "to")?;
    let full = bool_p(p, "full").unwrap_or(false);
    let d = diff(&from, &to, full).map_err(|e| bad(DIFF, e))?;
    Ok(d.to_json())
}

/// One side of the diff as sheet text: a sequence rendered now, or the text the call gave.
fn side(s: &Session, v: Option<&Value>, what: &str) -> Result<String> {
    let seq = match v {
        None | Some(Value::Null) if what == "to" => s.state.active_sequence.ok_or_else(|| bad(DIFF, "no sequence is open; give `to`"))?,
        None | Some(Value::Null) => return Err(bad(DIFF, "need `from`: a sequence id, or the text of a cut sheet made earlier")),
        Some(Value::Number(n)) => filmcraft_project::ItemId(n.as_u64().ok_or_else(|| bad(DIFF, format!("`{what}` must be a sequence id")))?),
        Some(Value::String(t)) if !t.trim().is_empty() && t.trim().bytes().all(|b| b.is_ascii_digit()) => {
            filmcraft_project::ItemId(t.trim().parse().map_err(|_| bad(DIFF, format!("`{what}` is not a sequence id")))?)
        }
        Some(Value::String(t)) => return Ok(t.clone()),
        Some(_) => return Err(bad(DIFF, format!("`{what}` is a sequence id or a cut sheet's text"))),
    };
    render_of(s, seq, Timecode::None, false).map_err(|e| bad(DIFF, format!("`{what}`: {e}")))
}

/// A parsed side, with each clip line's reading flags (off, link, speed, reverse, hold).
struct Side {
    sheet: Sheet,
    flags: HashMap<usize, String>,
}

impl Side {
    fn new(text: &str, what: &str) -> std::result::Result<Self, String> {
        let sheet = parse(text).map_err(|e| format!("{what}: {e}"))?;
        let lines: Vec<&str> = text.lines().collect();
        let flags = sheet.clips.iter().map(|r| (r.line, lines.get(r.line - 1).map_or(String::new(), |l| flags_of(l)))).collect();
        Ok(Self { sheet, flags })
    }
    fn path(&self, r: &ClipRow) -> String {
        self.sheet.files.get(&r.file).cloned().unwrap_or_else(|| r.file.clone())
    }
    fn flags(&self, r: &ClipRow) -> &str {
        self.flags.get(&r.line).map_or("", String::as_str)
    }
    fn head(&self) -> String {
        format!("sequence {} stamp {}", self.sheet.seq.map_or("?".into(), |q| q.to_string()), self.sheet.stamp.as_deref().unwrap_or("none"))
    }
}

/// The reading flags of a clip line: the words after its `#` that are not timecode.
fn flags_of(line: &str) -> String {
    // the first `#` outside a quoted label, after the anchor's own `#`
    let b = line.as_bytes();
    let mut i = line.find(char::is_whitespace).unwrap_or(line.len());
    let mut quoted = false;
    let mut escaped = false;
    while let Some(&c) = b.get(i) {
        match c {
            b'\\' if quoted && !escaped => escaped = true,
            b'"' if !escaped => {
                quoted = !quoted;
            }
            b'#' if !quoted => break,
            _ => escaped = false,
        }
        if c != b'\\' {
            escaped = false;
        }
        i += 1;
    }
    let tail = line.get(i + 1..).unwrap_or_default();
    let w: Vec<&str> = tail.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut k = 0;
    while let Some(word) = w.get(k) {
        match *word {
            "off" | "reverse" | "hold" => out.push((*word).to_string()),
            "link" | "speed" => {
                if let Some(v) = w.get(k + 1) {
                    out.push(format!("{word} {v}"));
                    k += 1;
                }
            }
            _ => {}
        }
        k += 1;
    }
    out.join(", ")
}

fn kind_of(track: &str) -> char {
    track.chars().next().map_or('?', |c| c.to_ascii_uppercase())
}

/// What happened to one clip.
#[derive(Clone, Debug)]
enum ClipChange {
    Changed { a: usize, b: usize, what: Vec<String> },
    Added(usize),
    Removed(usize),
}

/// The diff of two sheets.
pub struct Diff {
    from: Side,
    to: Side,
    clips: Vec<ClipChange>,
    /// Pure moves, as (index in `to`, seconds moved).
    moved: Vec<(usize, f64)>,
    clips_same: usize,
    markers: Vec<(Option<usize>, Option<usize>, Vec<String>)>,
    markers_moved: Vec<(usize, f64)>,
    markers_same: usize,
    full: bool,
}

/// Pairs `a` and `b` rows (by index) under `key`, among those still unmatched; first come first.
fn pair_by<K: std::hash::Hash + Eq>(
    a_free: &mut Vec<usize>,
    b_free: &mut Vec<usize>,
    out: &mut Vec<(usize, usize)>,
    ka: impl Fn(usize) -> Option<K>,
    kb: impl Fn(usize) -> Option<K>,
) {
    let mut by: HashMap<K, Vec<usize>> = HashMap::new();
    for &j in b_free.iter().rev() {
        if let Some(k) = kb(j) {
            by.entry(k).or_default().push(j);
        }
    }
    let mut used: HashSet<usize> = HashSet::new();
    a_free.retain(|&i| {
        let Some(j) = ka(i).and_then(|k| by.get_mut(&k)).and_then(Vec::pop) else { return true };
        used.insert(j);
        out.push((i, j));
        false
    });
    b_free.retain(|j| !used.contains(j));
}

/// The diff from sheet text `from` to sheet text `to` (see the module docs).
pub fn diff(from: &str, to: &str, full: bool) -> std::result::Result<Diff, String> {
    let a = Side::new(from, "from")?;
    let b = Side::new(to, "to")?;
    let (ac, bc) = (&a.sheet.clips, &b.sheet.clips);

    // clips: same id, then file + kind + source in, then file + kind with overlapping source
    let mut a_free: Vec<usize> = (0..ac.len()).collect();
    let mut b_free: Vec<usize> = (0..bc.len()).collect();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    pair_by(&mut a_free, &mut b_free, &mut pairs, |i| ac.get(i).map(|r| r.id), |j| bc.get(j).map(|r| r.id));
    let content = |side: &Side, r: &ClipRow| (side.path(r), kind_of(&r.track), fmt3(r.src));
    pair_by(&mut a_free, &mut b_free, &mut pairs, |i| ac.get(i).map(|r| content(&a, r)), |j| bc.get(j).map(|r| content(&b, r)));
    let mut b_left = b_free.clone();
    a_free.retain(|&i| {
        let Some(ra) = ac.get(i) else { return true };
        let span = |r: &ClipRow| (r.src, r.src + (r.tout - r.tin).max(0.0));
        let (a0, a1) = span(ra);
        let best = b_left
            .iter()
            .enumerate()
            .filter_map(|(n, &j)| {
                let rb = bc.get(j)?;
                if b.path(rb) != a.path(ra) || kind_of(&rb.track) != kind_of(&ra.track) {
                    return None;
                }
                let (b0, b1) = span(rb);
                let overlap = a1.min(b1) - a0.max(b0);
                (overlap > 0.0).then_some((n, j, overlap))
            })
            .max_by(|x, y| x.2.total_cmp(&y.2));
        let Some((n, j, _)) = best else { return true };
        b_left.remove(n);
        pairs.push((i, j));
        false
    });
    b_free = b_left;

    let mut clips = Vec::new();
    let mut moved = Vec::new();
    let mut clips_same = 0;
    for &(i, j) in &pairs {
        let (Some(ra), Some(rb)) = (ac.get(i), bc.get(j)) else { continue };
        let what = clip_changes(&a, ra, &b, rb);
        match what {
            None => clips_same += 1,
            Some(ClipWhat::Moved(d)) => moved.push((j, d)),
            Some(ClipWhat::Other(w)) => clips.push(ClipChange::Changed { a: i, b: j, what: w }),
        }
    }
    clips.extend(a_free.iter().map(|&i| ClipChange::Removed(i)));
    clips.extend(b_free.iter().map(|&j| ClipChange::Added(j)));
    // in the order of the film as it is now; removed clips where they stood
    let at = |c: &ClipChange| match c {
        ClipChange::Changed { b: j, .. } | ClipChange::Added(j) => bc.get(*j).map_or((0.0, 0), |r| (r.tin, 1)),
        ClipChange::Removed(i) => ac.get(*i).map_or((0.0, 0), |r| (r.tin, 0)),
    };
    clips.sort_by(|x, y| at(x).0.total_cmp(&at(y).0).then(at(x).1.cmp(&at(y).1)));

    // markers: same id, then same name and comment
    let (am, bm) = (&a.sheet.markers, &b.sheet.markers);
    let mut a_free: Vec<usize> = (0..am.len()).collect();
    let mut b_free: Vec<usize> = (0..bm.len()).collect();
    let mut mpairs = Vec::new();
    pair_by(&mut a_free, &mut b_free, &mut mpairs, |i| am.get(i).and_then(|m| m.id), |j| bm.get(j).and_then(|m| m.id));
    let mk = |m: &MarkerRow| (m.name.clone(), m.comment.clone());
    pair_by(&mut a_free, &mut b_free, &mut mpairs, |i| am.get(i).map(mk), |j| bm.get(j).map(mk));
    let mut markers = Vec::new();
    let mut markers_moved = Vec::new();
    let mut markers_same = 0;
    for &(i, j) in &mpairs {
        let (Some(ma), Some(mb)) = (am.get(i), bm.get(j)) else { continue };
        let mut what = Vec::new();
        if fmt3(ma.dur) != fmt3(mb.dur) {
            what.push(format!("duration {}>{}", fmt3(ma.dur), fmt3(mb.dur)));
        }
        if ma.name != mb.name {
            what.push(format!("name {}>{}", quote(&ma.name), quote(&mb.name)));
        }
        if ma.comment != mb.comment {
            what.push(format!("comment was {}", quote(&clip_text(&ma.comment, 80))));
        }
        let shift = mb.at - ma.at;
        if fmt3(ma.at) != fmt3(mb.at) {
            if what.is_empty() {
                markers_moved.push((j, shift));
                continue;
            }
            what.insert(0, format!("at {}>{}", fmt3(ma.at), fmt3(mb.at)));
        }
        if what.is_empty() {
            markers_same += 1;
        } else {
            markers.push((Some(i), Some(j), what));
        }
    }
    markers.extend(a_free.iter().map(|&i| (Some(i), None, Vec::new())));
    markers.extend(b_free.iter().map(|&j| (None, Some(j), Vec::new())));

    Ok(Diff { from: a, to: b, clips, moved, clips_same, markers, markers_moved, markers_same, full })
}

enum ClipWhat {
    Moved(f64),
    Other(Vec<String>),
}

/// How clip `ra` (in `a`) became `rb` (in `b`): `None` when the line reads the same.
fn clip_changes(a: &Side, ra: &ClipRow, b: &Side, rb: &ClipRow) -> Option<ClipWhat> {
    let mut what = Vec::new();
    let (din, dout, dsrc) = (rb.tin - ra.tin, rb.tout - ra.tout, rb.src - ra.src);
    let same = |x: f64, y: f64| fmt3(x) == fmt3(y);
    let in_changed = !same(ra.tin, rb.tin);
    let out_changed = !same(ra.tout, rb.tout);
    let src_changed = !same(ra.src, rb.src);
    if ra.track != rb.track {
        what.push(format!("track {}>{}", ra.track, rb.track));
    }
    if in_changed && out_changed && same(din, dout) {
        what.push(format!("moved {}", signed(din)));
        if src_changed {
            what.push(format!("slipped {}", signed(dsrc)));
        }
    } else {
        if in_changed {
            // a head trim moves the source in with the in point
            let head = src_changed && same(din, dsrc);
            what.push(format!("in {}>{}{}", fmt3(ra.tin), fmt3(rb.tin), if head { " (head trim)" } else { "" }));
            if src_changed && !head {
                what.push(format!("src {}>{}", fmt3(ra.src), fmt3(rb.src)));
            }
        } else if src_changed {
            what.push(format!("slipped {}", signed(dsrc)));
        }
        if out_changed {
            what.push(format!("out {}>{}", fmt3(ra.tout), fmt3(rb.tout)));
        }
    }
    if a.path(ra) != b.path(rb) {
        what.push(format!("file was {}", quote(super::default_label(&a.path(ra)))));
    }
    if a.sheet.label(ra) != b.sheet.label(rb) {
        what.push(format!("label was {}", quote(&a.sheet.label(ra))));
    }
    if a.flags(ra) != b.flags(rb) {
        let was = a.flags(ra);
        what.push(format!("was {}", if was.is_empty() { "plain" } else { was }));
    }
    if what.is_empty() {
        return None;
    }
    if what.len() == 1 && !src_changed && ra.track == rb.track && in_changed && out_changed && same(din, dout) {
        return Some(ClipWhat::Moved(din));
    }
    Some(ClipWhat::Other(what))
}

fn signed(v: f64) -> String {
    let t = fmt3(v);
    if t.starts_with('-') { t } else { format!("+{t}") }
}

fn clip_text(t: &str, max: usize) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max { one } else { format!("{}...", one.chars().take(max).collect::<String>()) }
}

/// Keys for the files the diff's lines name, numbered for this diff.
#[derive(Default)]
struct Files {
    keys: BTreeMap<String, usize>,
}

impl Files {
    fn key(&mut self, path: String) -> String {
        let n = self.keys.len() + 1;
        format!("f{}", *self.keys.entry(path).or_insert(n))
    }
}

fn anchor(r: &ClipRow) -> String {
    match &r.tag {
        Some(t) => format!("c{}#{t}", r.id),
        None => format!("c{}", r.id),
    }
}

fn clip_line(side: &Side, r: &ClipRow, files: &mut Files) -> String {
    let mut l = format!("{} {} {} {} {} {}", anchor(r), r.track, fmt3(r.tin), fmt3(r.tout), fmt3(r.src), files.key(side.path(r)));
    if let Some(label) = &r.label {
        let _ = write!(l, " {}", quote(label));
    }
    l
}

fn marker_line(m: &MarkerRow) -> String {
    let id = match (&m.id, &m.tag) {
        (Some(id), Some(t)) => format!("m{id}#{t}"),
        (Some(id), None) => format!("m{id}"),
        (None, _) => "m+".into(),
    };
    format!("{id} {} {} {} {}", fmt3(m.at), fmt3(m.dur), quote(&m.name), quote(&clip_text(&m.comment, 160)))
}

impl Diff {
    /// True when the two sheets show the same film.
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty() && self.moved.is_empty() && self.markers.is_empty() && self.markers_moved.is_empty()
    }

    fn counts(&self) -> (usize, usize, usize) {
        let mut n = (0, 0, 0);
        for c in &self.clips {
            match c {
                ClipChange::Changed { .. } => n.0 += 1,
                ClipChange::Added(_) => n.1 += 1,
                ClipChange::Removed(_) => n.2 += 1,
            }
        }
        n
    }

    /// The runs of clips that only moved: per track of `to`, neighbours moved by the same amount.
    fn runs(&self) -> Vec<Vec<usize>> {
        let shift: HashMap<usize, f64> = self.moved.iter().copied().collect();
        let bc = &self.to.sheet.clips;
        let mut tracks: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (j, r) in bc.iter().enumerate() {
            tracks.entry(r.track.as_str()).or_default().push(j);
        }
        let mut runs: Vec<Vec<usize>> = Vec::new();
        for (_, mut js) in tracks {
            js.sort_by(|x, y| bc.get(*x).map_or(0.0, |r| r.tin).total_cmp(&bc.get(*y).map_or(0.0, |r| r.tin)));
            let mut run: Vec<usize> = Vec::new();
            let mut run_d = String::new();
            for j in js {
                match shift.get(&j) {
                    Some(d) if !self.full && fmt3(*d) == run_d => run.push(j),
                    Some(d) => {
                        if !run.is_empty() {
                            runs.push(std::mem::take(&mut run));
                        }
                        run_d = fmt3(*d);
                        run.push(j);
                    }
                    None => {
                        if !run.is_empty() {
                            runs.push(std::mem::take(&mut run));
                        }
                        run_d.clear();
                    }
                }
            }
            if !run.is_empty() {
                runs.push(run);
            }
        }
        runs.sort_by(|x, y| {
            let t = |r: &Vec<usize>| r.first().and_then(|j| bc.get(*j)).map_or(0.0, |c| c.tin);
            t(x).total_cmp(&t(y))
        });
        runs
    }

    /// The diff as text.
    pub fn text(&self) -> String {
        let (changed, added, removed) = self.counts();
        let shift: HashMap<usize, f64> = self.moved.iter().copied().collect();
        let mut files = Files::default();
        let mut body = String::new();
        let (ac, bc) = (&self.from.sheet.clips, &self.to.sheet.clips);
        // clips, in the order of the film as it is now, the runs of moves in their place
        let mut lines: Vec<(f64, char, String)> = Vec::new();
        for c in &self.clips {
            match c {
                ClipChange::Changed { a: _, b, what } => {
                    if let Some(r) = bc.get(*b) {
                        lines.push((r.tin, kind_of(&r.track), format!("~{}  # {}", clip_line(&self.to, r, &mut files), what.join(", "))));
                    }
                }
                ClipChange::Added(j) => {
                    if let Some(r) = bc.get(*j) {
                        let f = self.to.flags(r);
                        let note = if f.is_empty() { String::new() } else { format!("  # {f}") };
                        lines.push((r.tin, kind_of(&r.track), format!("+{}{note}", clip_line(&self.to, r, &mut files))));
                    }
                }
                ClipChange::Removed(i) => {
                    if let Some(r) = ac.get(*i) {
                        lines.push((r.tin, kind_of(&r.track), format!("-{}  # as it was", clip_line(&self.from, r, &mut files))));
                    }
                }
            }
        }
        for run in self.runs() {
            let (Some(first), Some(last)) = (run.first().and_then(|j| bc.get(*j)), run.last().and_then(|j| bc.get(*j))) else { continue };
            let d = run.first().and_then(|j| shift.get(j)).copied().unwrap_or(0.0);
            if run.len() == 1 {
                lines.push((first.tin, kind_of(&first.track), format!("~{}  # moved {}", clip_line(&self.to, first, &mut files), signed(d))));
            } else {
                lines.push((
                    first.tin,
                    kind_of(&first.track),
                    format!(
                        "= {} {} clips {} to {} {} to {}  # moved {}",
                        first.track,
                        run.len(),
                        anchor(first),
                        anchor(last),
                        fmt3(first.tin),
                        fmt3(last.tout),
                        signed(d)
                    ),
                ));
            }
        }
        // by time, picture before sound where they start together
        lines.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1 == 'A').cmp(&(y.1 == 'A'))));
        let _ = writeln!(body, "# clips: ~ changed (its line now), + added, - removed (its line as it was), = clips that only moved");
        for (_, _, l) in &lines {
            let _ = writeln!(body, "{l}");
        }

        let (am, bm) = (&self.from.sheet.markers, &self.to.sheet.markers);
        let mut mlines: Vec<(f64, String)> = Vec::new();
        for (i, j, what) in &self.markers {
            match (i.and_then(|i| am.get(i)), j.and_then(|j| bm.get(j))) {
                (Some(_), Some(mb)) => mlines.push((mb.at, format!("~{}  # {}", marker_line(mb), what.join(", ")))),
                (None, Some(mb)) => mlines.push((mb.at, format!("+{}", marker_line(mb)))),
                (Some(ma), None) => mlines.push((ma.at, format!("-{}  # as it was", marker_line(ma)))),
                (None, None) => {}
            }
        }
        // markers that only moved, folded by amount
        let mut by: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for &(j, d) in &self.markers_moved {
            by.entry(signed(d)).or_default().push(j);
        }
        for (d, js) in by {
            let rows: Vec<&MarkerRow> = js.iter().filter_map(|j| bm.get(*j)).collect();
            if rows.len() == 1 || self.full {
                for m in rows {
                    mlines.push((m.at, format!("~{}  # moved {d}", marker_line(m))));
                }
            } else if let (Some(f), Some(l)) = (rows.iter().map(|m| m.at).reduce(f64::min), rows.iter().map(|m| m.at).reduce(f64::max)) {
                mlines.push((f, format!("= {} markers {} to {}  # moved {d}", rows.len(), fmt3(f), fmt3(l))));
            }
        }
        if !mlines.is_empty() {
            mlines.sort_by(|x, y| x.0.total_cmp(&y.0));
            let _ = writeln!(body, "# markers");
            for (_, l) in &mlines {
                let _ = writeln!(body, "{l}");
            }
        }

        let mut out = String::new();
        let _ = writeln!(out, "# Tokigami sheet diff: what changed from one cut sheet to the other, in seconds; after # what changed.");
        let _ = writeln!(out, "# Anchors on ~, + and = lines are the film's as it is now: edit by them with hyprcut.sheet.edit.");
        let _ = writeln!(out, "diff 1");
        let _ = writeln!(out, "from {}", self.from.head());
        let _ = writeln!(out, "to {}", self.to.head());
        let moved_clips = self.moved.len();
        if self.is_empty() {
            let _ = writeln!(out, "same {} clips, {} markers: no changes", self.clips_same, self.markers_same);
            return out;
        }
        let (mc, ma, mr) = self.markers.iter().fold((0, 0, 0), |n, (i, j, _)| match (i, j) {
            (Some(_), Some(_)) => (n.0 + 1, n.1, n.2),
            (None, Some(_)) => (n.0, n.1 + 1, n.2),
            _ => (n.0, n.1, n.2 + 1),
        });
        let _ = writeln!(
            out,
            "clips {changed} changed, {added} added, {removed} removed, {moved_clips} moved, {} same; markers {mc} changed, {ma} added, {mr} removed, {} moved, {} same",
            self.clips_same,
            self.markers_moved.len(),
            self.markers_same
        );
        let paths: Vec<String> = files.keys.keys().cloned().collect();
        let root = common_root(&paths);
        if let Some(r) = &root {
            let _ = writeln!(out, "root {}", quote(r));
        }
        let mut keyed: Vec<(&String, &usize)> = files.keys.iter().collect();
        keyed.sort_by_key(|(_, k)| **k);
        for (path, k) in keyed {
            let shown = match root.as_deref().and_then(|r| path.strip_prefix(r)) {
                Some(rest) => format!("./{rest}"),
                None => path.clone(),
            };
            let _ = writeln!(out, "f{k} {}", quote(&shown));
        }
        out.push_str(&body);
        out
    }

    /// The command's answer: the text, the counts and the changed clips as data (for a preview).
    pub fn to_json(&self) -> Value {
        let (changed, added, removed) = self.counts();
        let (ac, bc) = (&self.from.sheet.clips, &self.to.sheet.clips);
        let row = |side: &Side, r: &ClipRow| json!({"anchor": anchor(r), "id": r.id, "track": r.track, "in": r.tin, "out": r.tout, "src": r.src, "file": side.path(r)});
        let mut changes: Vec<Value> = Vec::new();
        for c in &self.clips {
            match c {
                ClipChange::Changed { a, b, what } => {
                    if let (Some(ra), Some(rb)) = (ac.get(*a), bc.get(*b)) {
                        changes.push(json!({"kind": "changed", "was": row(&self.from, ra), "now": row(&self.to, rb), "what": what}));
                    }
                }
                ClipChange::Added(j) => {
                    if let Some(r) = bc.get(*j) {
                        changes.push(json!({"kind": "added", "now": row(&self.to, r)}));
                    }
                }
                ClipChange::Removed(i) => {
                    if let Some(r) = ac.get(*i) {
                        changes.push(json!({"kind": "removed", "was": row(&self.from, r)}));
                    }
                }
            }
        }
        for &(j, d) in &self.moved {
            if let Some(r) = bc.get(j) {
                changes.push(json!({"kind": "moved", "now": row(&self.to, r), "by": d}));
            }
        }
        let (mc, ma, mr) = self.markers.iter().fold((0, 0, 0), |n, (i, j, _)| match (i, j) {
            (Some(_), Some(_)) => (n.0 + 1, n.1, n.2),
            (None, Some(_)) => (n.0, n.1 + 1, n.2),
            _ => (n.0, n.1, n.2 + 1),
        });
        json!({
            "diff": self.text(),
            "empty": self.is_empty(),
            "clips": {"changed": changed, "added": added, "removed": removed, "moved": self.moved.len(), "same": self.clips_same},
            "markers": {"changed": mc, "added": ma, "removed": mr, "moved": self.markers_moved.len(), "same": self.markers_same},
            "changes": changes,
        })
    }
}

#[cfg(test)]
#[path = "hyprcut_sheet_diff_tests.rs"]
pub(crate) mod tests;
