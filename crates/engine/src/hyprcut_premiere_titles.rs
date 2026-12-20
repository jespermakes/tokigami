//! Hyprcut: Premiere titles come in as Tokigami titles (Jesper Makes fork).
//!
//! `craft-prproj` reads a text graphic's words but carries the clip as an empty placeholder (an
//! adjustment-layer-like canvas). This module turns each such clip into a real graphic clip with
//! one text layer: the words, and the layer's place from Premiere's own Text component (Position,
//! Anchor Point, Scale, Rotation, Opacity), which are plain values in the project XML. Premiere's
//! point text and ours share an origin (the alignment point on the first baseline), so the words
//! land where they stood.
//!
//! Source Text is a binary payload with no published layout. [`payload_style`] reads only what
//! was checked against an export of a real project: the layer's own words (one string per layer,
//! where `craft-prproj` joins every layer's and once read an empty layer as "d"), its font size,
//! and centre alignment. Font, colour, stroke and animation are not carried, and
//! [`Titles::not_carried`] says so.
//!
//! Called from [`crate::hyprcut_premiere::prepare`] on the worker; no drive call here.

use std::collections::HashMap;

use filmcraft_geom::Vec2;
use filmcraft_project::graphic::{self, new_text_layer};
use filmcraft_project::{ItemId, ItemKind, Param, ParamValue, Project};

/// The place of a text layer as Premiere stored it (its static value, or its first keyframe).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TitleFacts {
    /// Position, normalised to the frame (`0..1` each way).
    pub position: Option<(f64, f64)>,
    /// Anchor Point, normalised to the frame.
    pub anchor: Option<(f64, f64)>,
    pub scale: Option<f64>,
    pub scale_width: Option<f64>,
    pub uniform: Option<bool>,
    pub rotation: Option<f64>,
    pub opacity: Option<f64>,
    /// The chosen layer's own words, read from its Source Text (None: use the reader's).
    pub words: Option<String>,
    /// Its font size in frame pixels.
    pub size: Option<f64>,
    /// Its alignment as our `align` choice (0 left, 1 centre), when known.
    pub align: Option<u32>,
    /// Its payload stored an alignment we have not checked: drawn left-aligned.
    pub align_unknown: bool,
    /// Text layers on the clip that have words; more than one are joined.
    pub named_layers: usize,
    /// A control of the layer is animated: its first value is used.
    pub animated: bool,
}

/// What [`carry`] did, for the report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Titles {
    /// Clips that became titles.
    pub carried: usize,
    /// Of those, clips whose several text layers were joined into one.
    pub joined: usize,
    /// Of those, clips with an animated layer (their first value is used).
    pub animated: usize,
    /// Of those, clips whose alignment could not be read (drawn left-aligned).
    pub align_unknown: usize,
    /// Graphic clips with no words (shapes, empty text): left as placeholders.
    pub left: usize,
    /// Clips that could not be told apart from another (same sequence, start and name).
    pub unsure: usize,
}

impl Titles {
    /// Lines for the not-carried list.
    pub fn not_carried(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.carried > 0 {
            v.push(format!(
                "{} title(s): words, place, size and alignment carried; Premiere's font, colour and stroke are not (they show in the default look)",
                self.carried
            ));
        }
        if self.joined > 0 {
            v.push(format!("{} title(s) had several text layers: their words are joined in one layer", self.joined));
        }
        if self.animated > 0 {
            v.push(format!("{} title(s) were animated: they hold their first position, scale and opacity", self.animated));
        }
        if self.align_unknown > 0 {
            v.push(format!("{} title(s) have an alignment Tokigami does not read: they are drawn left-aligned", self.align_unknown));
        }
        if self.left > 0 {
            v.push(format!("{} graphic clip(s) without words (shapes or empty text) are empty placeholders", self.left));
        }
        if self.unsure > 0 {
            v.push(format!("{} title(s) could not be matched to their clip and are empty placeholders", self.unsure));
        }
        v
    }
}

/// The value of a Premiere parameter: its first keyframe when animated, else its start value.
/// Returns (value, animated).
fn param_value<'a>(p: roxmltree::Node<'a, '_>) -> Option<(&'a str, bool)> {
    let text = |tag: &str| p.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(str::trim).filter(|t| !t.is_empty());
    let varying = text("IsTimeVarying") == Some("true");
    let first_key = text("Keyframes").and_then(|k| k.split(';').next()).and_then(|k| k.split(',').nth(1));
    match (varying, first_key) {
        (true, Some(v)) => Some((v, true)),
        _ => text("StartKeyframe").and_then(|k| k.split(',').nth(1)).map(|v| (v, false)),
    }
}

fn num(v: &str) -> Option<f64> {
    v.trim().trim_end_matches('.').parse::<f64>().ok().or_else(|| v.trim().parse().ok()).filter(|f: &f64| f.is_finite())
}

fn point(v: &str) -> Option<(f64, f64)> {
    let (x, y) = v.split_once(':')?;
    Some((num(x)?, num(y)?))
}

/// The text layers' places of each video clip (`VideoClipTrackItem`), by `ObjectID`, from the
/// project XML. A clip with several text layers takes the place of its one named layer, else of
/// its first.
pub fn title_facts(doc: &roxmltree::Document<'_>) -> HashMap<String, TitleFacts> {
    let root = doc.root_element();
    let ids: HashMap<&str, roxmltree::Node> = root.children().filter_map(|n| n.attribute("ObjectID").map(|id| (id, n))).collect();
    let refs = |n: roxmltree::Node<'_, '_>, tag: &str| -> Vec<roxmltree::Node<'_, '_>> {
        n.descendants().filter(|d| d.has_tag_name(tag)).filter_map(|d| ids.get(d.attribute("ObjectRef")?).copied()).collect()
    };
    let child =
        |n: roxmltree::Node<'_, '_>, tag: &str| n.descendants().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(str::trim).unwrap_or("").to_string();
    let mut out = HashMap::new();
    for (id, n) in &ids {
        if !n.has_tag_name("VideoClipTrackItem") {
            continue;
        }
        let layers: Vec<_> =
            refs(*n, "Components").into_iter().flat_map(|c| refs(c, "Component")).filter(|c| child(*c, "MatchName") == "AE.ADBE Text").collect();
        if layers.is_empty() {
            continue;
        }
        // each layer's own Source Text: a layer with words wins over an empty one
        let source = |c: roxmltree::Node<'_, '_>| {
            refs(c, "Param")
                .into_iter()
                .find(|p| child(*p, "ParameterID") == "1")
                .map(|p| payload_style(&b64(&child(p, "StartKeyframeValue"))))
                .unwrap_or_default()
        };
        let styles: Vec<_> = layers.iter().map(|c| source(*c)).collect();
        let worded: Vec<usize> = (0..layers.len()).filter(|i| styles[*i].words.is_some()).collect();
        let named: Vec<usize> = (0..layers.len()).filter(|i| !child(layers[*i], "InstanceName").is_empty()).collect();
        let pick = match (worded.as_slice(), named.as_slice()) {
            ([one], _) => *one,
            (_, [one]) => *one,
            _ => 0,
        };
        let (layer, style) = (layers[pick], styles[pick].clone());
        let mut f = TitleFacts {
            named_layers: worded.len().max(named.len()),
            words: if worded.len() == 1 { style.words } else { None },
            size: style.size,
            align: style.align,
            align_unknown: style.align_unknown,
            ..TitleFacts::default()
        };
        for p in refs(layer, "Param") {
            let Some((v, animated)) = param_value(p) else { continue };
            f.animated |= animated;
            match child(p, "ParameterID").as_str() {
                "3" => f.position = point(v),
                "4" => f.scale = num(v),
                "5" => f.scale_width = num(v),
                "6" => f.uniform = Some(v == "true"),
                "7" => f.rotation = num(v),
                "8" => f.opacity = num(v),
                "9" => f.anchor = point(v),
                _ => {}
            }
        }
        out.insert((*id).to_string(), f);
    }
    out
}

/// What [`payload_style`] could read from a Source Text payload.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PayloadStyle {
    pub words: Option<String>,
    pub size: Option<f64>,
    pub align: Option<u32>,
    pub align_unknown: bool,
}

/// Standard base64 (as the project XML stores binary values); None on a bad character.
fn b64(text: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let Some(v) = val(c) else { return Vec::new() };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn u32_at(b: &[u8], o: usize) -> Option<usize> {
    let s = b.get(o..o.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// Absolute offset of field `k` of the table at `t` (a little-endian offset table: the table
/// starts with a signed offset back to its field list).
fn field(b: &[u8], t: usize, k: usize) -> Option<usize> {
    let back = i32::from_le_bytes(b.get(t..t + 4)?.try_into().ok()?);
    let vt = usize::try_from(i64::try_from(t).ok()? - i64::from(back)).ok()?;
    let len = usize::from(u16::from_le_bytes(b.get(vt..vt + 2)?.try_into().ok()?));
    let slot = 4 + 2 * k;
    if slot + 2 > len {
        return None;
    }
    let at = usize::from(u16::from_le_bytes(b.get(vt + slot..vt + slot + 2)?.try_into().ok()?));
    (at != 0).then_some(t + at)
}

/// Read a Source Text payload: a 12-byte header (length, zero, `44 33 22 11`) and an offset table.
/// Size is field 19 of the style table (a float), alignment field 4 (2 is centre; absent is left;
/// other values were not seen and are reported). The words are the payload's last string that is
/// 4-byte aligned, exactly as long as its length prefix, NUL-terminated and printable; an empty
/// layer has none. Checked on a 10-title project against its export.
pub fn payload_style(payload: &[u8]) -> PayloadStyle {
    let mut out = PayloadStyle::default();
    if payload.len() < 16 || payload.get(8..12) != Some(&[0x44, 0x33, 0x22, 0x11][..]) {
        return out;
    }
    let b = &payload[12..];
    let style = u32_at(b, 0).and_then(|root| field(b, root, 0)).and_then(|f0| Some(f0 + u32_at(b, f0)?));
    if let Some(t) = style {
        out.size = field(b, t, 19)
            .and_then(|o| b.get(o..o + 4))
            .map(|s| f64::from(f32::from_le_bytes([s[0], s[1], s[2], s[3]])))
            .filter(|v| v.is_finite() && (1.0..=2000.0).contains(v));
        match field(b, t, 4).and_then(|o| u32_at(b, o)) {
            None | Some(0) => out.align = Some(0),
            Some(2) => out.align = Some(1),
            Some(_) => out.align_unknown = true,
        }
    }
    let mut o = 0;
    while o + 4 <= b.len() {
        if let Some(n) = u32_at(b, o).filter(|n| (1..=4096).contains(n))
            && let Some(bytes) = b.get(o + 4..o + 4 + n)
            && b.get(o + 4 + n) == Some(&0)
            && let Ok(t) = std::str::from_utf8(bytes)
            && t.chars().all(|c| !c.is_control() || "\r\n\t".contains(c))
            && t.chars().any(char::is_alphanumeric)
        {
            out.words = Some(t.replace("\r\n", "\n").replace('\r', "\n"));
            o += (4 + n + 1).next_multiple_of(4);
            continue;
        }
        o += 4;
    }
    out
}

/// A text layer for `words`, placed as `f` says on a `w` x `h` canvas.
pub fn layer_for(words: &str, f: &TitleFacts, (w, h): (u32, u32)) -> filmcraft_project::EffectInstance {
    let (w, h) = (f64::from(w), f64::from(h));
    let pos = f.position.map_or(Vec2::new(w / 2.0, h / 2.0), |(x, y)| Vec2::new(x * w, y * h));
    let mut e = new_text_layer(words, pos, f.size.unwrap_or(100.0));
    let mut set = |k: &str, v: ParamValue| {
        e.params.insert(k.into(), Param::new(v));
    };
    if let Some((x, y)) = f.anchor.filter(|a| *a != (0.0, 0.0)) {
        set("anchor", ParamValue::Vec2(Vec2::new(x * w, y * h)));
    }
    if let Some(s) = f.scale {
        set("scale", ParamValue::Float(s.clamp(0.0, 100_000.0)));
    }
    if let Some(s) = f.scale_width {
        set("scale_width", ParamValue::Float(s.clamp(0.0, 100_000.0)));
    }
    if let Some(u) = f.uniform {
        set("uniform_scale", ParamValue::Bool(u));
    }
    if let Some(r) = f.rotation {
        set("rotation", ParamValue::Float(r));
    }
    if let Some(a) = f.align {
        set("align", ParamValue::Choice(a));
    }
    if let Some(o) = f.opacity {
        set("opacity", ParamValue::Float(o.clamp(0.0, 100.0)));
    }
    let name = words.lines().find(|l| !l.trim().is_empty()).unwrap_or("Title").trim().to_string();
    set("name", ParamValue::Text(name));
    e
}

/// Turn the film's Premiere graphic placeholders that have words into titles. Clips are matched by
/// sequence name, start and clip name; a key two clips share is left alone and counted.
pub fn carry(fragment: &mut Project, doc: &craft_prproj::Document, facts: &HashMap<String, TitleFacts>) -> Titles {
    let mut out = Titles::default();
    // (sequence, start, label) → (words, place); None when two graphic clips share the key
    let mut keys: HashMap<(String, i64, String), Option<(String, TitleFacts)>> = HashMap::new();
    for seq in &doc.sequences {
        for it in seq.tracks.iter().filter(|t| t.kind == "video").flat_map(|t| &t.items) {
            if !(it.graphic || it.text.is_some()) {
                continue;
            }
            let Some(words) = it.text.as_deref().filter(|t| !t.trim().is_empty()) else {
                out.left += 1;
                continue;
            };
            let f = facts.get(&it.object_id).cloned().unwrap_or_default();
            // the layer's own words when the reader's joined text holds them (a check on our read)
            let words = match f.words.as_deref() {
                Some(own) if words.contains(own.trim_end()) => own.trim_end(),
                _ => words,
            };
            keys.entry((seq.name.clone(), it.start.0, it.label.clone()))
                .and_modify(|v| {
                    if v.take().is_some() {
                        out.unsure += 2;
                    } else {
                        out.unsure += 1;
                    }
                })
                .or_insert(Some((words.to_string(), f)));
        }
    }
    let placeholders: HashMap<ItemId, (u32, u32, filmcraft_time::FrameRate)> = fragment
        .items
        .iter()
        .filter_map(|(id, i)| match i.kind {
            ItemKind::AdjustmentLayer { width, height, rate, .. } => Some((*id, (width, height, rate))),
            _ => None,
        })
        .collect();
    let mut made: Vec<(ItemId, (u32, u32, filmcraft_time::FrameRate))> = Vec::new();
    for item in fragment.items.values_mut() {
        let name = item.name.clone();
        let Some(seq) = item.as_sequence_mut() else { continue };
        for it in seq.video_tracks.iter_mut().flat_map(|t| t.items.iter_mut()) {
            let Some(&canvas) = placeholders.get(&it.item) else { continue };
            let Some(Some((words, f))) = keys.get(&(name.clone(), it.start.0, it.name.clone())) else { continue };
            it.effects.insert(0, layer_for(words, f, (canvas.0, canvas.1)));
            graphic::ensure_layer_uids(&mut it.effects);
            out.carried += 1;
            out.joined += usize::from(f.named_layers > 1);
            out.animated += usize::from(f.animated);
            out.align_unknown += usize::from(f.align_unknown);
            made.push((it.item, canvas));
        }
    }
    for (id, (width, height, rate)) in made {
        if let Some(item) = fragment.items.get_mut(&id) {
            item.kind = ItemKind::Graphic { width, height, rate };
        }
    }
    out
}

/// The placeholder line `craft-prproj` reports for graphic clips (any count).
const PLACEHOLDER_LINE: &str = "graphic clips are carried as placeholders";

/// Carry the titles of the project `bytes` into `fragment`, and put what did and did not come in
/// `not_carried` in place of the reader's placeholder line. When the XML cannot be read, the
/// titles still get their words, at the frame's centre.
pub fn carry_into(bytes: &[u8], fragment: &mut Project, doc: &craft_prproj::Document, not_carried: &mut Vec<String>) -> Titles {
    let raw = crate::hyprcut_premiere::expand(bytes);
    let text = raw.as_deref().and_then(|r| std::str::from_utf8(r).ok());
    let parsed = text.and_then(|t| roxmltree::Document::parse(t).ok());
    let facts = parsed.as_ref().map(title_facts).unwrap_or_default();
    let titles = carry(fragment, doc, &facts);
    if titles != Titles::default() {
        not_carried.retain(|l| !l.contains(PLACEHOLDER_LINE));
        not_carried.splice(0..0, titles.not_carried());
    }
    titles
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<PremiereData>
<VideoClipTrackItem ObjectID="1"><ClipTrackItem><ComponentOwner><Components ObjectRef="2"/></ComponentOwner></ClipTrackItem></VideoClipTrackItem>
<VideoComponentChain ObjectID="2"><ComponentChain><Components><Component Index="0" ObjectRef="3"/><Component Index="1" ObjectRef="4"/></Components></ComponentChain></VideoComponentChain>
<VideoFilterComponent ObjectID="3"><Component><Params><Param Index="0" ObjectRef="10"/></Params></Component><MatchName>AE.ADBE Text</MatchName></VideoFilterComponent>
<VideoFilterComponent ObjectID="4"><Component><Params><Param Index="0" ObjectRef="11"/><Param Index="1" ObjectRef="12"/><Param Index="2" ObjectRef="13"/></Params><InstanceName>Making a desk</InstanceName></Component><MatchName>AE.ADBE Text</MatchName></VideoFilterComponent>
<PointComponentParam ObjectID="10"><ParameterID>3</ParameterID><StartKeyframe>-91445760000000000,0.5:0.5,0,0</StartKeyframe></PointComponentParam>
<PointComponentParam ObjectID="11"><ParameterID>3</ParameterID><StartKeyframe>-91445760000000000,0.0467:0.2808,0,0</StartKeyframe></PointComponentParam>
<VideoComponentParam ObjectID="12"><ParameterID>4</ParameterID><StartKeyframe>-91445760000000000,80.,0,0</StartKeyframe></VideoComponentParam>
<VideoComponentParam ObjectID="13"><ParameterID>8</ParameterID><IsTimeVarying>true</IsTimeVarying><StartKeyframe>-91445760000000000,100.,0,0</StartKeyframe><Keyframes>0,0.,0,0;5,100.,0,0;</Keyframes></VideoComponentParam>
</PremiereData>"#;

    /// A Source Text payload as Premiere lays it out: header, root table, style table (alignment
    /// field 4, size field 19), the font name, then the words.
    fn payload(align: Option<u32>, size: f32, strings: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 76];
        b[0..4].copy_from_slice(&12u32.to_le_bytes()); // root table at 12
        b[4..6].copy_from_slice(&6u16.to_le_bytes()); // its field list: one field at +4
        b[6..8].copy_from_slice(&8u16.to_le_bytes());
        b[8..10].copy_from_slice(&4u16.to_le_bytes());
        b[12..16].copy_from_slice(&8i32.to_le_bytes()); // back to 4
        b[16..20].copy_from_slice(&48u32.to_le_bytes()); // field 0 → style table at 64
        b[20..22].copy_from_slice(&44u16.to_le_bytes()); // style field list: 20 fields
        b[22..24].copy_from_slice(&12u16.to_le_bytes());
        if align.is_some() {
            b[24 + 8..24 + 10].copy_from_slice(&4u16.to_le_bytes()); // field 4 at +4
        }
        b[24 + 38..24 + 40].copy_from_slice(&8u16.to_le_bytes()); // field 19 at +8
        b[64..68].copy_from_slice(&44i32.to_le_bytes()); // back to 20
        b[68..72].copy_from_slice(&align.unwrap_or(0).to_le_bytes());
        b[72..76].copy_from_slice(&size.to_le_bytes());
        for t in strings {
            b.extend_from_slice(&(t.len() as u32).to_le_bytes());
            b.extend_from_slice(t.as_bytes());
            b.push(0);
            while !b.len().is_multiple_of(4) {
                b.push(0);
            }
        }
        let mut out = Vec::new();
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 0x44, 0x33, 0x22, 0x11]);
        out.extend_from_slice(&b);
        out
    }

    #[test]
    fn source_text_gives_the_layers_own_words_size_and_alignment() {
        let left = payload_style(&payload(None, 95.65, &["LucidaSans-TypewriterBold", "Making a desk\rfrom pallets ..."]));
        assert_eq!(left.words.as_deref(), Some("Making a desk\nfrom pallets ..."), "the words, not the font name");
        assert!(left.size.is_some_and(|s| (s - 95.65).abs() < 0.01));
        assert_eq!(left.align, Some(0));
        let centre = payload_style(&payload(Some(2), 95.65, &["LucidaSans-TypewriterBold", "Follow along "]));
        assert_eq!(centre.align, Some(1), "Premiere's 2 is centre");
        let odd = payload_style(&payload(Some(7), 95.65, &["Font", "Hi there"]));
        assert!(odd.align_unknown, "an alignment we never checked is said, not guessed");
        let empty = payload_style(&payload(None, 95.65, &[]));
        assert_eq!(empty.words, None, "an empty layer has no words (the reader once made it \"d\")");
        assert_eq!(payload_style(b"not a payload"), PayloadStyle::default());
    }

    #[test]
    fn a_title_takes_the_place_of_its_named_text_layer() {
        let doc = roxmltree::Document::parse(XML).unwrap();
        let f = title_facts(&doc).remove("1").unwrap();
        assert_eq!(f.position, Some((0.0467, 0.2808)), "the named layer, not the empty one before it");
        assert_eq!(f.scale, Some(80.0));
        assert_eq!(f.opacity, Some(0.0), "an animated control holds its first keyframe");
        assert!(f.animated);
        assert_eq!(f.named_layers, 1);
    }

    /// A Premiere title with words came in as an empty placeholder.
    #[test]
    fn a_premiere_graphic_with_words_becomes_a_title_on_its_clip() {
        let rate = filmcraft_time::FrameRate::new(30, 1);
        let mut p = Project::new("short");
        let ph = p.add_item(
            "Making a desk",
            filmcraft_project::Label::Lavender,
            ItemKind::AdjustmentLayer { width: 1080, height: 1920, rate, duration: filmcraft_time::Tick(1) },
            None,
        );
        let settings = filmcraft_project::SequenceSettings { width: 1080, height: 1920, ..Default::default() };
        let seq = p.new_sequence("Sequence 01", settings, 2, 0, None);
        let start = filmcraft_time::Tick::from_seconds_f64(3.0);
        let s = p.items.get_mut(&seq).and_then(|i| i.as_sequence_mut()).unwrap();
        let clip: filmcraft_project::TrackItem = serde_json::from_value(serde_json::json!({
            "id": 7, "item": ph.0, "name": "Making a desk", "label": "Lavender", "start": start.0,
            "duration": filmcraft_time::Tick::from_seconds_f64(2.0).0, "source_in": 0, "speed": 1.0,
            "reverse": false, "enabled": true, "link": null, "group": null, "effects": [], "markers": [], "gain_db": 0.0
        }))
        .unwrap();
        s.video_tracks[1].items.push(clip);
        let doc: craft_prproj::Document = serde_json::from_value(serde_json::json!({
            "sequences": [{"object_uid": "u", "name": "Sequence 01", "width": 1080, "height": 1920, "work_out": 0,
                "tracks": [{"kind": "video", "index": 1, "muted": false, "items": [{
                    "object_id": "1", "graphic": true, "label": "Making a desk", "start": start.0, "end": start.0 + 1,
                    "source_in": 0, "source_out": 1, "speed": 1.0, "media_path": null, "nested_sequence": null,
                    "text": "Making a desk\nfrom pallets ...", "audio_category": null, "effects": [], "motion": {}, "transitions": []}]}]}]
        }))
        .unwrap();
        let facts = title_facts(&roxmltree::Document::parse(XML).unwrap());
        let titles = carry(&mut p, &doc, &facts);
        assert_eq!(titles.carried, 1, "{titles:?}");
        assert!(matches!(p.items[&ph].kind, ItemKind::Graphic { width: 1080, height: 1920, .. }));
        let s = p.items[&seq].as_sequence().unwrap();
        let spec = graphic::eval_layer(&s.video_tracks[1].items[0].effects[0], filmcraft_time::Tick(0), (1080, 1920)).unwrap();
        let graphic::LayerContent::Text(t) = &spec.content else { panic!("not text") };
        assert_eq!(t.text, "Making a desk\nfrom pallets ...");
        assert!(spec.transform.position.x < 100.0 && (spec.transform.position.y - 539.0).abs() < 1.0, "{:?}", spec.transform.position);
        assert!(titles.not_carried().iter().any(|l| l.contains("font")), "what did not come is said");
    }
}
