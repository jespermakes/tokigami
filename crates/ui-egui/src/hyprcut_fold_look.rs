//! The frame look: Tokigami's mark is one frame of film, a red square with sprocket holes along
//! its top and bottom edges and its top-right corner folded down; on the start page and the
//! splash a film strip runs across the page and the mark is its one red frame. "Fold time"
//! without Japanese signs: the name's meaning is said in words on About.
//!
//! - Where it shows: the mark wherever the seal sat (top bar, splash, start page, cards, About,
//!   busy spells), the top bar's start, the strip and tag line of the splash and the start page,
//!   the empty viewers and the empty timeline.
//! - Colours: the mark keeps the brand red ([`crate::hyprcut_brand::SEAL_RED`]); everything else
//!   comes from [`crate::hyprcut::palette`], so every Omarchy theme applies.
//! - Picked from eight options drawn side by side (`docs/tokigami/look-less-japanese-2026-12-20.md`).

use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use crate::hyprcut_brand::SEAL_RED;

/// The name's meaning in words, for About.
pub const MEANING: &str = "toki, time + kami, paper: the paper you fold time on";

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

// ------------------------------------------------------------------ the mark

/// Draws the mark, `side` square at `min`, `t` seconds into a busy spell (`None` at rest):
/// one frame of film: the red square, sprocket holes cut through along its top and bottom edges,
/// its top-right corner turned down onto it, the flap lighter, the crease lit. Busy: the corner
/// breathes, folding further and back.
pub fn paint_mark(p: &Painter, min: Pos2, side: f32, t: Option<f64>) {
    let s = side;
    let r = Rect::from_min_size(min, vec2(s, s));
    let breathe = t.map_or(0.0, |t| (t * 2.2).sin() as f32 * 0.10);
    let fold = (0.42 + breathe) * s;
    let under = mix(SEAL_RED, Color32::BLACK, 0.40);
    let flap = mix(SEAL_RED, Color32::WHITE, 0.30);
    let lit = mix(SEAL_RED, Color32::WHITE, 0.70);
    let a = pos2(r.max.x - fold, r.min.y);
    let b = pos2(r.max.x, r.min.y + fold);
    let tip = pos2(r.max.x - fold, r.min.y + fold);
    p.add(Shape::convex_polygon(vec![r.min, a, b, r.max, r.left_bottom()], SEAL_RED, Stroke::NONE));
    if s >= 14.0 {
        // sprocket holes along the top and bottom edges; none under the fold
        let desk = crate::hyprcut::palette().desk;
        let h = (s * 0.075).max(1.0);
        let n = 5;
        for i in 0..n {
            let x = r.min.x + s * (0.13 + 0.74 * i as f32 / (n - 1) as f32) - h / 2.0;
            p.rect_filled(Rect::from_min_size(pos2(x, r.max.y - s * 0.07 - h), vec2(h, h)), 0.0, desk);
            if x + h < a.x - h * 0.5 {
                p.rect_filled(Rect::from_min_size(pos2(x, r.min.y + s * 0.07), vec2(h, h)), 0.0, desk);
            }
        }
    }
    let sh = (s * 0.05).max(1.0);
    p.add(Shape::convex_polygon(vec![a + vec2(0.0, sh), b + vec2(-sh, 0.0), tip + vec2(-sh * 0.6, sh * 0.6)], under, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![a, b, tip], flap, Stroke::NONE));
    // the lit crease: a band along the fold, inside the flap, so nothing pokes past the corner
    let c = (s * 0.04).max(1.0);
    p.add(Shape::convex_polygon(vec![a, b, b - vec2(c, 0.0), a + vec2(0.0, c)], lit, Stroke::NONE));
    if t.is_some() {
        p.ctx().request_repaint();
    }
}

// ------------------------------------------------------------------ the top bar

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// The top bar's start: the mark and TOKIGAMI, nothing else. `false` with the skin off.
pub fn topbar_start(ui: &mut egui::Ui) -> bool {
    if !crate::hyprcut::enabled() {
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

// ------------------------------------------------------------------ the strip

/// Behind the mark on the start page and the splash: a film strip across `room`, its frames
/// lined up so one frame sits at `center`, where the mark (`mark` square) is drawn: the mark is
/// that frame, red and with its corner folded. The other frames fade toward the page's edges.
pub fn backdrop(p: &Painter, room: Rect, center: Pos2, mark: f32) {
    let pal = crate::hyprcut::palette();
    let fw = mark * 1.25; // one frame and its gap
    let h = mark * 1.22;
    let y0 = center.y - h / 2.0;
    let face = mix(pal.desk, pal.text, 0.08);
    p.rect_filled(Rect::from_min_max(pos2(room.min.x, y0), pos2(room.max.x, y0 + h)), 0.0, face);
    let edge = pal.text.gamma_multiply(0.20);
    p.line_segment([pos2(room.min.x, y0), pos2(room.max.x, y0)], Stroke::new(1.0, edge));
    p.line_segment([pos2(room.min.x, y0 + h), pos2(room.max.x, y0 + h)], Stroke::new(1.0, edge));
    let n = ((room.width() / fw) / 2.0).ceil() as i32 + 1;
    let hole = (mark * 0.075).max(2.0);
    for k in -n..=n {
        let cx = center.x + k as f32 * fw;
        let away = (k.unsigned_abs() as f32 / n.max(1) as f32).min(1.0);
        let a = 1.0 - away * 0.8;
        if k != 0 {
            let fr = Rect::from_center_size(pos2(cx, center.y), vec2(mark, mark));
            p.rect_stroke(fr, 0.0, Stroke::new(1.0, pal.text.gamma_multiply(0.16 * a)), egui::StrokeKind::Inside);
        }
        // sprocket holes in the margins above and below each frame
        for i in 0..4 {
            let x = cx - fw / 2.0 + fw * (i as f32 + 0.5) / 4.0;
            for y in [y0 + (h - mark) * 0.25, y0 + h - (h - mark) * 0.25] {
                p.rect_filled(Rect::from_center_size(pos2(x, y), vec2(hole, hole)), 1.0, pal.desk.gamma_multiply(0.9));
            }
        }
    }
    // a soft accent light behind the red frame
    for (r, a) in [(mark * 1.1, 0.04), (mark * 0.8, 0.07)] {
        p.circle_filled(center, r, pal.accent.gamma_multiply(a));
    }
}

// ------------------------------------------------------------------ tag line

/// The tag line, FOLD TIME spaced wide in the accent, centred at `cx`, `y`; `size` is the text's.
pub fn tag_line(p: &Painter, cx: f32, y: f32, size: f32) {
    let pal = crate::hyprcut::palette();
    let font = FontId::monospace(size);
    let gap = size * 0.55;
    let tw = crate::hyprcut_look::spaced_width(p.ctx(), "FOLD TIME", &font, gap);
    crate::hyprcut_look::spaced(p, pos2(cx - tw / 2.0, y), "FOLD TIME", font, pal.accent, gap);
}

// ------------------------------------------------------------------ empty states

/// Line art for an empty place (the viewer, the timeline) centred on `c`, `w` wide: three frames
/// of film in outline, the middle one with its corner folded, in the accent.
pub fn empty_art(p: &Painter, c: Pos2, w: f32) {
    let pal = crate::hyprcut::palette();
    let fw = w / 3.0;
    let side = fw * 0.78;
    let h = side * 1.3;
    let r = Rect::from_center_size(c, vec2(w, h));
    p.rect_stroke(r, 0.0, Stroke::new(1.2, pal.dim), egui::StrokeKind::Inside);
    let hs = (side * 0.07).max(1.5);
    for k in 0..3 {
        let cx = r.min.x + fw * (k as f32 + 0.5);
        let fr = Rect::from_center_size(pos2(cx, c.y), vec2(side, side));
        for i in 0..4 {
            let x = cx - fw / 2.0 + fw * (i as f32 + 0.5) / 4.0;
            for y in [r.min.y + (h - side) * 0.25, r.max.y - (h - side) * 0.25] {
                p.rect_stroke(Rect::from_center_size(pos2(x, y), vec2(hs, hs)), 0.0, Stroke::new(1.0, pal.dim), egui::StrokeKind::Inside);
            }
        }
        if k == 1 {
            let f = side * 0.38;
            let s = Stroke::new(1.6, pal.accent);
            p.add(Shape::closed_line(vec![fr.min, pos2(fr.max.x - f, fr.min.y), pos2(fr.max.x, fr.min.y + f), fr.max, fr.left_bottom()], s));
            p.add(Shape::closed_line(vec![pos2(fr.max.x - f, fr.min.y), pos2(fr.max.x, fr.min.y + f), pos2(fr.max.x - f, fr.min.y + f)], s));
        } else {
            p.rect_stroke(fr, 0.0, Stroke::new(1.0, pal.dim.gamma_multiply(0.7)), egui::StrokeKind::Inside);
        }
    }
}
