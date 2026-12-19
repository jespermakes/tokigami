// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork (Jesper Makes): the readable layout of a `.tokigami` film.
//!
//! [`layout`] takes the compact bytes the encoder writes and lays them out one value per line,
//! indented, the way a person or an agent reads a file and the way `git diff` compares it. A
//! value whose whole text fits on its line (`"anchor": {"value": {"Vec2": {"x": 960.0, "y": 540.0}}}`)
//! stays on that line, so a clip is a screenful and not a hundred lines of braces.
//!
//! Only whitespace between tokens is added: every key, string and number is the encoder's own,
//! in the encoder's own order (struct fields as declared, maps sorted), so the film decodes to the
//! same project and one edit changes only the lines that hold it. The layout depends on nothing
//! but the bytes, so the same film always gives the same file.
//!
//! The engine decides which files get it (`filmcraft_engine::hyprcut_format`): a `.tokigami` with
//! the fork on. A `.fcproj` is never laid out.

/// The widest line, in bytes with its indent, that a value is kept on one line for.
pub const WIDTH: usize = 100;
/// Spaces per level.
const INDENT: usize = 2;

/// Lay out compact JSON (no whitespace between tokens, as `serde_json::to_vec` writes it).
/// Anything that is not balanced JSON comes back unchanged.
pub fn layout(compact: &[u8]) -> Vec<u8> {
    let Some(spans) = Spans::scan(compact).filter(|_| !compact.is_empty()) else { return compact.to_vec() };
    let mut out = Vec::with_capacity(compact.len() + compact.len() / 2);
    // one entry per open container: whether it is laid out over lines
    let mut open: Vec<bool> = Vec::new();
    let mut col = 0usize;
    let mut i = 0usize;
    while let Some(&b) = compact.get(i) {
        match b {
            b'"' => {
                let end = string_end(compact, i);
                out.extend_from_slice(compact.get(i..end).unwrap_or_default());
                col += end - i;
                i = end;
                continue;
            }
            b'{' | b'[' => {
                let inline = open.last().is_some_and(|over| !over) || spans.inline_width(i).is_some_and(|w| col + w <= WIDTH);
                out.push(b);
                col += 1;
                if !inline {
                    open.push(true);
                    col = newline(&mut out, open.len());
                } else {
                    open.push(false);
                }
            }
            b'}' | b']' => {
                if open.pop() == Some(true) {
                    col = newline(&mut out, open.len());
                }
                out.push(b);
                col += 1;
            }
            b',' => {
                out.push(b',');
                if open.last() == Some(&true) {
                    col = newline(&mut out, open.len());
                } else {
                    out.push(b' ');
                    col += 2;
                }
            }
            b':' => {
                out.extend_from_slice(b": ");
                col += 2;
            }
            _ => {
                out.push(b);
                col += 1;
            }
        }
        i += 1;
    }
    out.push(b'\n');
    out
}

/// Start a new line at `depth` levels; the new column.
fn newline(out: &mut Vec<u8>, depth: usize) -> usize {
    out.push(b'\n');
    let n = depth * INDENT;
    out.resize(out.len() + n, b' ');
    n
}

/// The index just past the string that opens at `start` (a `"`), or the end of the input.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// Where each container closes, and how many separators lie inside it, from one pass.
struct Spans {
    /// `(open, close, separators inside)` for every container, sorted by `open`.
    spans: Vec<(usize, usize, usize)>,
}

impl Spans {
    fn scan(bytes: &[u8]) -> Option<Self> {
        let mut spans = Vec::new();
        // per open container: its index in `spans` and the separator count when it opened
        let mut stack: Vec<(usize, usize)> = Vec::new();
        let mut seps = 0usize;
        let mut i = 0usize;
        while let Some(&b) = bytes.get(i) {
            match b {
                b'"' => {
                    i = string_end(bytes, i);
                    continue;
                }
                b'{' | b'[' => {
                    stack.push((spans.len(), seps));
                    spans.push((i, i, 0));
                }
                b'}' | b']' => {
                    let (at, before) = stack.pop()?;
                    let span = spans.get_mut(at)?;
                    span.1 = i;
                    span.2 = seps - before;
                }
                b',' | b':' => seps += 1,
                b' ' | b'\n' | b'\r' | b'\t' => return None, // not compact: leave it as it is
                _ => {}
            }
            i += 1;
        }
        stack.is_empty().then_some(Self { spans })
    }

    /// The width of the container opening at `open` written on one line (each separator gets a space).
    fn inline_width(&self, open: usize) -> Option<usize> {
        let k = self.spans.binary_search_by_key(&open, |s| s.0).ok()?;
        let &(o, c, seps) = self.spans.get(k)?;
        Some(c - o + 1 + seps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn laid(v: &Value) -> String {
        String::from_utf8(layout(&serde_json::to_vec(v).unwrap())).unwrap()
    }

    #[test]
    fn the_layout_holds_the_same_value() {
        let v = json!({"name": "dør, \"til\" {workshop}: [a]", "n": [1, 2.5, -3e-7, null, true],
            "deep": {"a": {"b": {"c": [{"x": "y\\"}, {}, []]}}}, "long": "x".repeat(300)});
        let text = laid(&v);
        assert!(text.lines().count() > 1, "{text}");
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), v);
        assert!(text.contains(r#"dør, \"til\" {workshop}: [a]"#), "strings are copied as they are");
    }

    #[test]
    fn a_short_value_stays_on_its_line_and_a_long_one_opens_up() {
        let v = json!({"anchor": {"value": {"Vec2": {"x": 960.0, "y": 540.0}}}, "items": (0..60).collect::<Vec<_>>()});
        let text = laid(&v);
        assert!(text.lines().any(|l| l.trim() == r#""anchor": {"value": {"Vec2": {"x": 960.0, "y": 540.0}}},"#), "{text}");
        assert!(text.lines().count() > 60, "a list wider than a line gets a line per entry");
        assert!(text.lines().all(|l| l.len() <= WIDTH), "no line runs past the width: {text}");
    }

    #[test]
    fn anything_but_compact_balanced_json_is_left_alone() {
        for bad in [&b"{\"a\":[1,2}"[..], b"{\"a\": 1}", b"[[]", b""] {
            assert_eq!(layout(bad), bad);
        }
    }
}
