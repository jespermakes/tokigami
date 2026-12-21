//! Fold-time look trial: three ways to make Tokigami look less Japanese and more "fold time",
//! side by side with today's look, from one build, so the maintainers can pick from pictures.
//!
//! - The switch: `HYPRCUT_FOLD_LOOK` = `today` (the default, nothing changes), `seal` (the red
//!   seal stays, every other kanji goes, folded film frames behind it), `crease` (a fold mark in
//!   place of the seal and one glowing crease across the page) or `ribbon` (a film strip folded
//!   back on itself as the mark, a strip with a twist across the page). Read once, at start.
//! - Where it shows: the mark wherever the seal sat (top bar, splash, start page, cards, About),
//!   the top bar's start, the backdrop and tag line of the splash and the start page, the empty
//!   viewer and the empty timeline.
//! - Colours: the mark keeps the seal's red ([`crate::hyprcut_brand::SEAL_RED`]); everything else
//!   comes from [`crate::hyprcut::palette`], so every Omarchy theme applies.
//!
//! Once one is picked it becomes the look and this switch goes.

use std::sync::OnceLock;

use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use crate::hyprcut_brand::SEAL_RED;

/// Which look the trial shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Today's look: the 時 seal, 時を折る and folded space.
    Today,
    /// The red seal stays as the mark; no other kanji; folded film frames behind it.
    Seal,
    /// A fold mark and one glowing crease across the page.
    Crease,
    /// A film strip folded back on itself, and a strip with a twist across the page.
    Ribbon,
}

impl Variant {
    pub fn parse(s: &str) -> Variant {
        match s.trim().to_lowercase().as_str() {
            "seal" | "quiet" | "b" => Variant::Seal,
            "crease" | "c" => Variant::Crease,
            "ribbon" | "strip" | "d" => Variant::Ribbon,
            _ => Variant::Today,
        }
    }
}

/// The look in use: `HYPRCUT_FOLD_LOOK`, read once. Today's with the skin off.
pub fn variant() -> Variant {
    static V: OnceLock<Variant> = OnceLock::new();
    if !crate::hyprcut::enabled() {
        return Variant::Today;
    }
    *V.get_or_init(|| std::env::var("HYPRCUT_FOLD_LOOK").map_or(Variant::Today, |s| Variant::parse(&s)))
}

/// True when the 時を折る picture still shows (today's look only).
pub fn kanji_tag() -> bool {
    variant() == Variant::Today
}

/// The name's meaning in words, for About in the new looks.
pub const MEANING: &str = "toki, time + kami, paper: the paper you fold time on";

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

// ------------------------------------------------------------------ the marks

/// The mark of the look in use, `side` square at `min`, `t` seconds into a busy spell (`None`
/// at rest). `false` when the look keeps the seal: the caller draws it.
pub fn paint_mark(painter: &Painter, min: Pos2, side: f32, t: Option<f64>) -> bool {
    match variant() {
        Variant::Today | Variant::Seal => false,
        Variant::Crease => {
            crease_mark(painter, min, side, t);
            true
        }
        Variant::Ribbon => {
            ribbon_mark(painter, min, side, t);
            true
        }
    }
}

/// The crease mark: the red square with its top-right corner folded down along a diagonal
/// crease, the flap a lighter red, the crease lit. Busy: a light runs along the crease.
fn crease_mark(p: &Painter, min: Pos2, side: f32, t: Option<f64>) {
    let s = side;
    let r = Rect::from_min_size(min, vec2(s, s));
    let fold = 0.46 * s; // how far down the corner folds
    let under = mix(SEAL_RED, Color32::BLACK, 0.38);
    let flap = mix(SEAL_RED, Color32::WHITE, 0.32);
    let lit = mix(SEAL_RED, Color32::WHITE, 0.72);
    // the sheet, less the corner that folded away
    let a = pos2(r.max.x - fold, r.min.y);
    let b = pos2(r.max.x, r.min.y + fold);
    p.add(Shape::convex_polygon(vec![r.min, a, b, r.max, r.left_bottom()], SEAL_RED, Stroke::NONE));
    // the flap, turned over onto the sheet, with its shadow beneath
    let tip = pos2(r.max.x - fold, r.min.y + fold);
    let sh = (s * 0.05).max(1.0);
    p.add(Shape::convex_polygon(vec![a + vec2(0.0, sh), b + vec2(-sh, 0.0), tip + vec2(-sh * 0.6, sh * 0.6)], under, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![a, b, tip], flap, Stroke::NONE));
    // the long crease the corner points at: a thin cut running on down the sheet
    let w = (s * 0.045).max(1.0);
    let end = pos2(r.min.x + s * 0.18, r.max.y - s * 0.18);
    p.line_segment([tip, end], Stroke::new(w, under));
    p.line_segment([a, b], Stroke::new(w, lit));
    if let Some(t) = t {
        // busy: a light runs from the fold down the crease and back
        let k = ((t * 1.4).sin() * 0.5 + 0.5) as f32;
        let at = tip + (end - tip) * k;
        p.circle_filled(at, (s * 0.07).max(1.5), lit);
        p.ctx().request_repaint();
    }
}

/// The ribbon mark: a film strip running right, folded down at a 45° crease, and folded again to
/// run back left: time folded back on itself. Front faces red with sprocket holes, the back face
/// a darker red, the creases lit. Busy: the holes run along the strip, as film through a gate.
fn ribbon_mark(p: &Painter, min: Pos2, side: f32, t: Option<f64>) {
    let s = side;
    let w = s * 0.34; // the strip's width
    let x0 = min.x;
    let x1 = min.x + s;
    let (y0, y1) = (min.y, min.y + s);
    let back = mix(SEAL_RED, Color32::BLACK, 0.42);
    let lit = mix(SEAL_RED, Color32::WHITE, 0.62);
    // top run (front), right fall (back), bottom run (front); the folds are 45° mitres
    let top = vec![pos2(x0, y0), pos2(x1, y0), pos2(x1 - w, y0 + w), pos2(x0, y0 + w)];
    let fall = vec![pos2(x1, y0), pos2(x1, y1), pos2(x1 - w, y1 - w), pos2(x1 - w, y0 + w)];
    let bottom = vec![pos2(x0, y1 - w), pos2(x1 - w, y1 - w), pos2(x1, y1), pos2(x0, y1)];
    p.add(Shape::convex_polygon(fall, back, Stroke::NONE));
    p.add(Shape::convex_polygon(top, SEAL_RED, Stroke::NONE));
    p.add(Shape::convex_polygon(bottom, SEAL_RED, Stroke::NONE));
    let cw = (s * 0.04).max(1.0);
    p.line_segment([pos2(x1, y0), pos2(x1 - w, y0 + w)], Stroke::new(cw, lit));
    p.line_segment([pos2(x1, y1), pos2(x1 - w, y1 - w)], Stroke::new(cw, lit));
    // sprocket holes along both edges of the two front runs; too small to read below 20 points
    if s >= 20.0 {
        let hole = (w * 0.17).max(1.0);
        let step = hole * 2.2;
        let phase = t.map_or(0.0, |t| ((t * 2.0).fract() as f32) * step);
        let len = s - w - hole;
        for (y_top, dir) in [(y0, 1.0f32), (y1 - w, -1.0)] {
            for edge in [w * 0.16, w * 0.84 - hole] {
                let mut d = phase;
                while d < len {
                    // top run moves right, bottom run moves left, as one strip would
                    let x = if dir > 0.0 { x0 + d } else { x1 - w - hole - d };
                    if x >= x0 && x + hole <= x1 - w {
                        p.rect_filled(Rect::from_min_size(pos2(x, y_top + edge), vec2(hole, hole)), 0.0, crate::hyprcut::palette().desk);
                    }
                    d += step;
                }
            }
        }
        if t.is_some() {
            p.ctx().request_repaint();
        }
    }
}

// ------------------------------------------------------------------ the top bar

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// The top bar's start in the new looks: the mark and TOKIGAMI, nothing else. `false` in
/// today's look (the caller draws today's).
pub fn topbar_start(ui: &mut egui::Ui) -> bool {
    if variant() == Variant::Today {
        return false;
    }
    let p = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    let (mark, word_size, gap) = (18.0, 14.0, 4.0);
    let word_w = crate::hyprcut_look::spaced_width(&ctx, "TOKIGAMI", &semibold(word_size), gap);
    let width = 6.0 + mark + 12.0 + word_w + 14.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, ui.available_height().max(mark)), egui::Sense::hover());
    let painter = ui.painter();
    let y = rect.center().y;
    crate::hyprcut_busy::paint_mark(painter, pos2(rect.min.x + 6.0, y - mark / 2.0), mark);
    crate::hyprcut_look::spaced(painter, pos2(rect.min.x + 6.0 + mark + 12.0, y), "TOKIGAMI", semibold(word_size), p.text, gap);
    true
}

// ------------------------------------------------------------------ the backdrop

/// Behind the mark on the start page and the splash. `center` is the mark's centre, `room` the
/// rect the backdrop may use, `outer` and `inner` the sizes today's folded space uses.
pub fn backdrop(p: &Painter, room: Rect, center: Pos2, outer: f32, inner: f32) {
    match variant() {
        Variant::Today => crate::hyprcut_look::folded_space(p, center, outer, inner),
        Variant::Seal => folded_film(p, center, outer, inner),
        // the mark sits on the crease, as a sun on the horizon
        Variant::Crease => horizon_crease(p, room, center.y),
        // the strip runs behind the mark and turns over beside it
        Variant::Ribbon => twisted_strip(p, room, center.y + inner * 0.25, inner * 0.62),
    }
}

/// Today's folded space, but the squares are film frames: each one a frame with its sprocket
/// holes, turned a little and smaller, falling in toward the mark. Every ninth in the accent.
fn folded_film(p: &Painter, center: Pos2, outer: f32, inner: f32) {
    let pal = crate::hyprcut::palette();
    let turn = 0.07f32;
    let shrink = 1.0 / (turn.cos() + turn.sin());
    let mut half = outer;
    let mut angle = 0.0f32;
    let steps = 30;
    for k in 0..steps {
        if half < inner {
            break;
        }
        let near = k as f32 / steps as f32;
        let accent = k % 7 == 3;
        let base = if accent { pal.accent } else { pal.title };
        let color = base.gamma_multiply(if accent { 0.16 + 0.30 * near } else { 0.05 + 0.16 * near });
        let (s, c) = angle.sin_cos();
        // a 16:9 frame, as film is
        let (hx, hy) = (half, half * 0.62);
        let at = |x: f32, y: f32| center + vec2(x * c - y * s, x * s + y * c);
        let pts: Vec<Pos2> = [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy), (-hx, -hy)].iter().map(|&(x, y)| at(x, y)).collect();
        p.add(Shape::line(pts, Stroke::new(if accent { 1.3 } else { 1.0 }, color)));
        // the sprocket holes along the long edges, as short ticks, on every other frame
        let holes = if k % 2 == 0 { 10 } else { 0 };
        for i in 0..holes {
            let x = -hx + (i as f32 + 0.5) * (2.0 * hx / holes as f32);
            let d = (hy * 0.10).clamp(1.5, 9.0);
            for y in [-hy - d * 1.6, hy + d * 0.6] {
                p.line_segment([at(x - d * 0.4, y), at(x - d * 0.4, y + d)], Stroke::new(1.0, color));
            }
        }
        half *= shrink;
        angle += turn;
    }
}

/// One crease across the whole page, as a sheet folded once and opened again: the upper sheet a
/// shade lighter, the crease a thin accent line with a soft glow either side.
fn horizon_crease(p: &Painter, room: Rect, y: f32) {
    let pal = crate::hyprcut::palette();
    let upper = Rect::from_min_max(room.min, pos2(room.max.x, y));
    p.rect_filled(upper, 0.0, mix(pal.desk, pal.text, 0.035));
    for (d, a) in [(9.0, 0.03), (6.0, 0.05), (4.0, 0.08), (2.5, 0.14), (1.5, 0.25)] {
        p.rect_filled(Rect::from_min_max(pos2(room.min.x, y - d), pos2(room.max.x, y + d)), 0.0, pal.accent.gamma_multiply(a));
    }
    p.line_segment([pos2(room.min.x, y), pos2(room.max.x, y)], Stroke::new(1.5, pal.accent));
    // the two edges of the fold, where the page bends: a short slant at each side
    let k = (room.height() * 0.06).min(40.0);
    for (x, dx) in [(room.min.x, 1.0f32), (room.max.x, -1.0)] {
        p.add(Shape::convex_polygon(vec![pos2(x, y - k), pos2(x + dx * k * 0.35, y), pos2(x, y)], pal.text.gamma_multiply(0.10), Stroke::NONE));
    }
}

/// A film strip across the page on a long wave, with one half twist in the middle where the
/// strip turns over: the strip narrows to its edge there and the twist glows in the accent.
fn twisted_strip(p: &Painter, room: Rect, y: f32, width: f32) {
    let pal = crate::hyprcut::palette();
    let n = 160;
    let amp = (room.height() * 0.03).min(28.0);
    let twist = 0.74f32; // where along the page the strip turns over
    let mut front: Vec<(Pos2, Pos2, f32)> = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let u = i as f32 / n as f32;
        let x = room.min.x + u * room.width();
        let cy = y + amp * (u * std::f32::consts::TAU * 0.9 + 1.2).sin();
        // the half twist: the visible width follows a cosine through zero at `twist`
        let d = (u - twist) / 0.11;
        let k = if d.abs() < 1.0 { (d * std::f32::consts::FRAC_PI_2).sin() } else { d.signum() };
        let hw = width * 0.5 * k;
        front.push((pos2(x, cy - hw), pos2(x, cy + hw), k));
    }
    let face = mix(pal.desk, pal.text, 0.10);
    let back = mix(pal.desk, pal.text, 0.05);
    let mut mesh = egui::Mesh::default();
    for w in front.windows(2) {
        let (a0, a1, k) = w[0];
        let (b0, b1, _) = w[1];
        let c = if k >= 0.0 { face } else { back };
        let idx = mesh.vertices.len() as u32;
        for v in [a0, a1, b1, b0] {
            mesh.colored_vertex(v, c);
        }
        mesh.add_triangle(idx, idx + 1, idx + 2);
        mesh.add_triangle(idx, idx + 2, idx + 3);
    }
    p.add(Shape::mesh(mesh));
    // edges, frame lines and sprocket holes
    let edge = pal.text.gamma_multiply(0.22);
    p.add(Shape::line(front.iter().map(|f| f.0).collect(), Stroke::new(1.0, edge)));
    p.add(Shape::line(front.iter().map(|f| f.1).collect(), Stroke::new(1.0, edge)));
    for (i, (a, b, k)) in front.iter().enumerate() {
        if k.abs() < 0.6 {
            continue;
        }
        let hole = pal.desk.gamma_multiply(0.9);
        if i % 3 == 0 {
            let h = (width * 0.07).max(2.0);
            for t in [0.12f32, 0.88] {
                let c = *a + (*b - *a) * t;
                p.rect_filled(Rect::from_center_size(c, vec2(h, h * k.abs())), 0.0, hole);
            }
        }
        if i % 9 == 4 {
            p.line_segment([*a + (*b - *a) * 0.24, *a + (*b - *a) * 0.76], Stroke::new(1.0, pal.text.gamma_multiply(0.10)));
        }
    }
    // the twist glows
    let at = (twist * n as f32) as usize;
    let c = front.get(at).map_or(pos2(room.center().x, y), |f| pos2(f.0.x, (f.0.y + f.1.y) / 2.0));
    for (r, a) in [(width * 0.9, 0.05), (width * 0.6, 0.09), (width * 0.35, 0.16), (width * 0.16, 0.35)] {
        p.circle_filled(c, r, pal.accent.gamma_multiply(a));
    }
    // where the strip stands nearly edge on, its edge is the fold, lit in the accent
    let crease: Vec<Pos2> = front.iter().filter(|f| f.2.abs() < 0.45).map(|f| pos2(f.0.x, (f.0.y + f.1.y) / 2.0)).collect();
    p.add(Shape::line(crease, Stroke::new(2.5, pal.accent)));
}

// ------------------------------------------------------------------ tag line

/// The tag line centred at `cx`, `y`: today's 時を折る plus "fold time"; in the new looks
/// "fold time" alone, spaced wide in the accent. `size` is the Latin text's size.
pub fn tag_line(p: &Painter, cx: f32, y: f32, size: f32, jp_height: f32) {
    let pal = crate::hyprcut::palette();
    let ctx = p.ctx();
    let font = FontId::monospace(size);
    if kanji_tag() {
        let tw = crate::hyprcut_look::spaced_width(ctx, crate::hyprcut_look::TAG, &font, 5.0);
        let gap = 0.72 * jp_height;
        let line = crate::hyprcut_look::tag_jp_width(jp_height) + gap + tw;
        let jw = crate::hyprcut_look::paint_tag_jp(p, pos2(cx - line / 2.0, y), jp_height, pal.accent);
        crate::hyprcut_look::spaced(p, pos2(cx - line / 2.0 + jw + gap, y), crate::hyprcut_look::TAG, font, pal.accent, 5.0);
        return;
    }
    let gap = size * 0.55;
    let tw = crate::hyprcut_look::spaced_width(ctx, "FOLD TIME", &font, gap);
    crate::hyprcut_look::spaced(p, pos2(cx - tw / 2.0, y), "FOLD TIME", font, pal.accent, gap);
}

// ------------------------------------------------------------------ empty states

/// Line art for an empty place (the viewer, the timeline) centred above `c`, about `w` wide.
/// Nothing in today's look.
pub fn empty_art(p: &Painter, c: Pos2, w: f32) {
    match variant() {
        Variant::Today => {}
        Variant::Seal | Variant::Ribbon => folded_strip_art(p, c, w),
        Variant::Crease => {
            // the page's crease, small: a sheet folded once and opened, the upper half lighter
            let room = Rect::from_min_max(pos2(c.x - w / 2.0, c.y - w * 0.2), pos2(c.x + w / 2.0, c.y + w * 0.04));
            horizon_crease(p, room, c.y);
        }
    }
}

/// A short film strip in outline, folded down at a crease and back again, the crease in the
/// accent: the empty place's picture in the seal and ribbon looks.
fn folded_strip_art(p: &Painter, c: Pos2, w: f32) {
    let pal = crate::hyprcut::palette();
    let line = Stroke::new(1.2, pal.dim);
    let sw = w * 0.16; // strip width
    let run = w * 0.42;
    let drop = sw * 1.7;
    // a Z: the top run goes right, folds down at a 45° crease, and folds again to run on right
    let x0 = c.x - w / 2.0;
    let xa = x0 + run;
    let top = c.y - drop / 2.0 - sw / 2.0;
    let low = top + drop;
    let x1 = c.x + w / 2.0;
    let poly = |pts: Vec<Pos2>, s: Stroke| p.add(Shape::closed_line(pts, s));
    poly(vec![pos2(x0, top), pos2(xa + sw, top), pos2(xa, top + sw), pos2(x0, top + sw)], line);
    // the fall shows the strip's back: fainter
    poly(vec![pos2(xa + sw, top), pos2(xa + sw, low), pos2(xa, low + sw), pos2(xa, top + sw)], Stroke::new(1.0, pal.dim.gamma_multiply(0.55)));
    poly(vec![pos2(xa + sw, low), pos2(x1, low), pos2(x1, low + sw), pos2(xa, low + sw)], line);
    // the creases, in the accent
    p.line_segment([pos2(xa + sw, top), pos2(xa, top + sw)], Stroke::new(1.6, pal.accent));
    p.line_segment([pos2(xa + sw, low), pos2(xa, low + sw)], Stroke::new(1.6, pal.accent));
    // sprocket holes on both runs
    let h = (sw * 0.18).max(1.5);
    let mut x = x0 + h;
    while x + h < xa - h {
        for e in [0.14f32, 0.86] {
            p.rect_stroke(Rect::from_center_size(pos2(x, top + sw * e), vec2(h, h)), 0.0, Stroke::new(1.0, pal.dim), egui::StrokeKind::Inside);
        }
        x += h * 2.4;
    }
    let mut x = xa + sw + h * 2.0;
    while x + h < x1 - h {
        for e in [0.14f32, 0.86] {
            p.rect_stroke(Rect::from_center_size(pos2(x, low + sw * e), vec2(h, h)), 0.0, Stroke::new(1.0, pal.dim), egui::StrokeKind::Inside);
        }
        x += h * 2.4;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_or_missing_choice_is_todays_look() {
        assert_eq!(Variant::parse(""), Variant::Today);
        assert_eq!(Variant::parse("nonsense"), Variant::Today);
        assert_eq!(Variant::parse(" Ribbon\n"), Variant::Ribbon);
    }
}
