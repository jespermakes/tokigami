// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork: a serde `Deserializer` that reads a film the way the Rust types read it, and
//! writes down what they asked for.
//!
//! The film types (`Project` and everything under it, much of it from craft-libs) derive serde's
//! `Deserialize` and nothing else, so there is no schema crate to ask. Every derived (and hand
//! written) `Deserialize` does tell its deserializer what it wants, though: a struct with these
//! fields, an enum with these variants, an option, a list, a string. [`Tracer`] answers those
//! requests and records them, which turns the types themselves into a schema
//! (`hyprcut_schema::film_schema`). The same walk over a real file keeps the JSON path of every
//! value, so a film that does not read says where (`hyprcut_schema::validate`).
//!
//! Two modes:
//! - [`Mode::Validate`]: walk a JSON document, keep the path, record nothing, note keys no field
//!   reads.
//! - [`Mode::Explore`]: no document at all. Every value is made up (an empty string, a zero, one
//!   list element, one variant), so every field and variant the types can reach gets visited. A
//!   made-up value a type refuses (a colour must look like `#RRGGBB`) is a decision point: the next
//!   run tries the next seed, or leaves that optional value out, until the walk gets through.

use serde::de::{self, DeserializeOwned, DeserializeSeed, Deserializer as _, EnumAccess, IntoDeserializer, MapAccess, SeqAccess, VariantAccess, Visitor};
use serde_json::{Map, Value};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

/// Integer widths, for the bounds a schema states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Int {
    U8,
    U16,
    U32,
    U64,
    U128,
    I8,
    I16,
    I32,
    I64,
    I128,
}

impl Int {
    pub(crate) fn signed(self) -> bool {
        matches!(self, Int::I8 | Int::I16 | Int::I32 | Int::I64 | Int::I128)
    }

    /// Inclusive bounds that fit a JSON number exactly, or `None` past 64 bits.
    pub(crate) fn bounds(self) -> Option<(i128, i128)> {
        Some(match self {
            Int::U8 => (0, u8::MAX.into()),
            Int::U16 => (0, u16::MAX.into()),
            Int::U32 => (0, u32::MAX.into()),
            Int::U64 => (0, u64::MAX.into()),
            Int::I8 => (i8::MIN.into(), i8::MAX.into()),
            Int::I16 => (i16::MIN.into(), i16::MAX.into()),
            Int::I32 => (i32::MIN.into(), i32::MAX.into()),
            Int::I64 => (i64::MIN.into(), i64::MAX.into()),
            Int::U128 | Int::I128 => return None,
        })
    }
}

/// What a type asked for at one place in the film.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Shape {
    /// Never reached.
    #[default]
    Unknown,
    /// The type took whatever was there (`deserialize_any`: untagged and internally tagged enums,
    /// flattened fields, `serde_json::Value`).
    Any,
    Bool,
    Int(Int),
    Float,
    Str,
    Bytes,
    Unit,
    Option(Box<Shape>),
    Seq(Box<Shape>),
    Tuple(Vec<Shape>),
    /// A map; JSON keys are strings, `key` says what the type reads them as.
    Map(Box<Shape>, Box<Shape>),
    /// A named struct, enum, newtype or tuple struct: an index into [`Registry::types`].
    Named(usize),
}

/// Fold what another visit saw into what was seen before.
pub(crate) fn merge(into: &mut Shape, other: Shape) {
    if other == Shape::Unknown {
        return;
    }
    if *into == Shape::Unknown {
        *into = other;
        return;
    }
    match (into, other) {
        (Shape::Option(a), Shape::Option(b)) | (Shape::Seq(a), Shape::Seq(b)) => merge(a, *b),
        (Shape::Tuple(a), Shape::Tuple(b)) if a.len() == b.len() => a.iter_mut().zip(b).for_each(|(x, y)| merge(x, y)),
        (Shape::Map(ak, av), Shape::Map(bk, bv)) => {
            merge(ak, *bk);
            merge(av, *bv);
        }
        (a, b) if *a == b => {}
        (a, _) => *a = Shape::Any,
    }
}

/// One field of a struct.
#[derive(Debug)]
pub(crate) struct Field {
    pub name: &'static str,
    pub shape: Shape,
    /// The reader refuses the struct without it (found by leaving it out of a made-up film).
    pub required: bool,
    /// The walk left it out once to find out (so `required: false` is known, not a guess).
    pub probed: bool,
}

#[derive(Debug, Default)]
pub(crate) struct StructDef {
    pub fields: Vec<Field>,
    /// (alias, field): serde lists a field's other names (`#[serde(alias)]`) among the fields.
    pub aliases: Vec<(&'static str, &'static str)>,
}

#[derive(Debug)]
pub(crate) struct Variant {
    pub name: &'static str,
    pub seen: bool,
    /// The variant carries no data (written as its bare name).
    pub unit: bool,
    pub content: Shape,
}

#[derive(Debug)]
pub(crate) enum Kind {
    Struct(StructDef),
    Newtype(Shape),
    TupleStruct(Shape),
    UnitStruct,
    Enum(Vec<Variant>),
}

#[derive(Debug)]
pub(crate) struct Named {
    pub name: String,
    /// The type's key: its tag, name and field or variant list (two Rust types may share a name).
    pub key: String,
    pub kind: Kind,
}

/// Every named type reached, in the order first reached.
#[derive(Debug, Default)]
pub(crate) struct Registry {
    pub types: Vec<Named>,
    index: HashMap<String, usize>,
    /// The same entries by where serde keeps the name and the list (both `'static`), so a type seen
    /// again costs no key text.
    seen: HashMap<(&'static str, usize, usize), HashMap<String, usize>>,
}

impl Registry {
    /// The entry for a type, made on first sight. Two Rust types may share a name (`Mode`), so a
    /// type is known by its name and its field or variant list together.
    fn entry(&mut self, tag: &'static str, name: &str, names: &'static [&'static str], make: impl FnOnce() -> Kind) -> usize {
        let at = (tag, names.as_ptr() as usize, names.len());
        if let Some(i) = self.seen.get(&at).and_then(|by_name| by_name.get(name)) {
            return *i;
        }
        let key = format!("{tag}:{name}:{}", names.join(","));
        let i = self.index.get(&key).copied().unwrap_or(self.types.len());
        self.seen.entry(at).or_default().insert(name.to_string(), i);
        if i < self.types.len() {
            return i;
        }
        let i = self.types.len();
        self.types.push(Named { name: name.to_string(), key: key.clone(), kind: make() });
        self.index.insert(key, i);
        i
    }

    fn struct_entry(&mut self, name: &str, fields: &'static [&'static str]) -> usize {
        self.entry("struct", name, fields, || {
            let fields = fields.iter().map(|f| Field { name: f, shape: Shape::Unknown, required: false, probed: false }).collect();
            Kind::Struct(StructDef { fields, aliases: Vec::new() })
        })
    }

    fn is_alias(&self, ty: usize, name: &str) -> bool {
        matches!(self.types.get(ty), Some(Named { kind: Kind::Struct(def), .. }) if def.aliases.iter().any(|(a, _)| *a == name))
    }

    /// A struct's fields under their own names (no aliases).
    fn own_fields(&self, ty: usize) -> Vec<&'static str> {
        match self.types.get(ty) {
            Some(Named { kind: Kind::Struct(def), .. }) => def.fields.iter().map(|f| f.name).filter(|n| !def.aliases.iter().any(|(a, _)| a == n)).collect(),
            _ => Vec::new(),
        }
    }

    fn set_required(&mut self, ty: usize, field: &str, required: bool) {
        if let Some(Named { kind: Kind::Struct(def), .. }) = self.types.get_mut(ty)
            && let Some(f) = def.fields.iter_mut().find(|f| f.name == field)
        {
            f.required |= required;
            f.probed = true;
        }
    }

    /// serde refused `field` twice in one made-up struct: one of its neighbours in the field list
    /// is another name for it (serde lists a field's names together, sorted). The neighbour that
    /// shares the longer start with it is taken. True when this is news.
    fn learn_alias(&mut self, ty: usize, field: &str) -> bool {
        let Some(Named { kind: Kind::Struct(def), .. }) = self.types.get_mut(ty) else { return false };
        let Some(i) = def.fields.iter().position(|f| f.name == field) else { return false };
        let primary = def.fields[i].name;
        let shared = |j: usize| def.fields.get(j).map_or(0, |f| f.name.chars().zip(primary.chars()).take_while(|(a, b)| a == b).count());
        let before = i.checked_sub(1).filter(|j| !def.aliases.iter().any(|(a, _)| *a == def.fields[*j].name));
        let after = Some(i + 1).filter(|j| *j < def.fields.len() && !def.aliases.iter().any(|(a, _)| *a == def.fields[*j].name));
        let pick = match (before, after) {
            (Some(b), Some(a)) => Some(if shared(a) > shared(b) { a } else { b }),
            (b, a) => b.or(a),
        };
        match pick.and_then(|j| def.fields.get(j)) {
            Some(alias) => {
                def.aliases.push((alias.name, primary));
                true
            }
            None => false,
        }
    }

    fn enum_entry(&mut self, name: &str, variants: &'static [&'static str]) -> usize {
        self.entry("enum", name, variants, || {
            Kind::Enum(variants.iter().map(|v| Variant { name: v, seen: false, unit: false, content: Shape::Unknown }).collect())
        })
    }

    fn merge_field(&mut self, ty: usize, field: usize, shape: Shape) {
        if let Some(Named { kind: Kind::Struct(def), .. }) = self.types.get_mut(ty)
            && let Some(f) = def.fields.get_mut(field)
        {
            merge(&mut f.shape, shape);
        }
    }

    fn merge_inner(&mut self, ty: usize, shape: Shape) {
        if let Some(Kind::Newtype(s) | Kind::TupleStruct(s)) = self.types.get_mut(ty).map(|t| &mut t.kind) {
            merge(s, shape);
        }
    }

    fn note_variant(&mut self, ty: usize, variant: usize, unit: bool, shape: Shape) {
        if let Some(Named { kind: Kind::Enum(vs), .. }) = self.types.get_mut(ty)
            && let Some(v) = vs.get_mut(variant)
        {
            v.seen = true;
            v.unit |= unit;
            merge(&mut v.content, shape);
        }
    }

    fn unexplored(&self, ty: usize) -> Vec<usize> {
        match self.types.get(ty).map(|t| &t.kind) {
            Some(Kind::Enum(vs)) => vs.iter().enumerate().filter(|(_, v)| !v.seen).map(|(i, _)| i).collect(),
            _ => Vec::new(),
        }
    }
}

/// The error a traced type gives back: its own message, kept whole.
#[derive(Debug)]
pub(crate) struct TraceError(pub String);

impl fmt::Display for TraceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TraceError {}

impl de::Error for TraceError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        TraceError(msg.to_string())
    }
}

fn json_err(e: serde_json::Error) -> TraceError {
    TraceError(e.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Validate,
    Explore,
}

/// Made-up strings, tried in turn where a type refuses the one before.
const STR_SEEDS: &[&str] = &["", "#000000", "0", "a", "https://example.com/", "00000000-0000-0000-0000-000000000000", "1970-01-01T00:00:00Z", "00:00:00:00"];
const INT_SEEDS: &[u64] = &[0, 1, 25];
const FLOAT_SEEDS: &[f64] = &[0.0, 1.0];
/// How often one named type may sit inside itself in a made-up film.
const MAX_SELF_NESTING: usize = 1;
/// Backstop on how deep a made-up value goes.
const MAX_DEPTH: usize = 96;
/// Keys no field reads, kept before the rest are only counted.
const MAX_WARNINGS: usize = 50;

/// A made-up choice in one Explore run: `n` ways to go at `path`.
#[derive(Debug)]
struct Point {
    path: String,
    tag: &'static str,
    n: usize,
    /// For an enum: which type, so a run can go to the variants nobody has visited yet.
    ty: Option<usize>,
}

/// Shared state of one walk.
pub(crate) struct Ctx {
    mode: Cell<Mode>,
    pub reg: RefCell<Registry>,
    /// (path, message) of keys no field reads (Validate mode).
    pub warnings: RefCell<Vec<(String, String)>>,
    pub more_warnings: Cell<usize>,
    /// The innermost path where the last walk failed.
    err_path: RefCell<Option<String>>,
    points: RefCell<Vec<Point>>,
    picks: RefCell<HashMap<(String, &'static str), usize>>,
    tried: RefCell<HashSet<(String, usize)>>,
    /// Named types being made up right now, innermost last.
    stack: RefCell<Vec<usize>>,
    /// Struct types made up in this run.
    visited: RefCell<HashSet<usize>>,
    /// A field to leave out of a made-up struct, to learn whether the reader needs it.
    skip: Cell<Option<(usize, &'static str)>>,
    /// The last run learnt something (a field alias) that makes the same choices worth a rerun.
    learned: Cell<bool>,
    /// Hyprcut fork (lean film, AF-9): what a Validate walk saw, and fields it hides from the types.
    pub lean: RefCell<Option<LeanRec>>,
}

/// What a Validate walk notes for the lean film writer (`hyprcut_lean`). Paths are JSON Pointers
/// into the walked document.
#[derive(Debug, Default)]
pub(crate) struct LeanRec {
    /// Every struct read from an object: its path and type.
    pub structs: Vec<(String, usize)>,
    /// Paths whose keys are names (a struct's fields, an enum's variant), not data (a map's keys).
    pub named_keys: HashSet<String>,
    /// Every `i64` read from the document (times are `i64` ticks; ids are unsigned).
    pub i64s: Vec<String>,
    /// (type key, field) the walk leaves out of every struct, so the type fills in its default.
    pub hide: HashSet<(String, String)>,
    /// (struct path, type, field) of each field left out.
    pub hidden: Vec<(String, usize, &'static str)>,
    /// `hide` by type, filled as types are met.
    pub hide_by_type: HashMap<usize, Vec<&'static str>>,
}

impl Ctx {
    pub(crate) fn new(mode: Mode) -> Self {
        Ctx {
            mode: Cell::new(mode),
            reg: RefCell::default(),
            warnings: RefCell::default(),
            more_warnings: Cell::new(0),
            err_path: RefCell::default(),
            points: RefCell::default(),
            picks: RefCell::default(),
            tried: RefCell::default(),
            stack: RefCell::default(),
            learned: Cell::new(false),
            visited: RefCell::default(),
            skip: Cell::new(None),
            lean: RefCell::default(),
        }
    }

    pub(crate) fn set_mode(&self, mode: Mode) {
        self.mode.set(mode);
    }

    fn recording(&self) -> bool {
        self.mode.get() != Mode::Validate
    }

    fn exploring(&self) -> bool {
        self.mode.get() == Mode::Explore
    }

    /// The way to go at a made-up choice (0 the first time), registered for this run.
    fn choose(&self, path: &str, tag: &'static str, n: usize, ty: Option<usize>) -> usize {
        self.points.borrow_mut().push(Point { path: path.to_string(), tag, n, ty });
        self.picks.borrow().get(&(path.to_string(), tag)).copied().unwrap_or(0).min(n.saturating_sub(1))
    }

    fn note_err(&self, path: &str) {
        let mut e = self.err_path.borrow_mut();
        if e.is_none() {
            *e = Some(path.to_string());
        }
    }

    fn warn(&self, path: String, message: String) {
        if self.mode.get() != Mode::Validate {
            return;
        }
        let mut w = self.warnings.borrow_mut();
        if w.len() < MAX_WARNINGS {
            w.push((path, message));
        } else {
            self.more_warnings.set(self.more_warnings.get() + 1);
        }
    }

    fn reset_run(&self) {
        self.points.borrow_mut().clear();
        self.stack.borrow_mut().clear();
        *self.err_path.borrow_mut() = None;
        self.learned.set(false);
        self.visited.borrow_mut().clear();
    }

    /// After a failed run: take the next way at the innermost choice above the failure that has
    /// one left. False when none has.
    fn advance_after_error(&self) -> bool {
        let err = self.err_path.borrow().clone().unwrap_or_default();
        let points = self.points.borrow();
        let mut picks = self.picks.borrow_mut();
        for p in points.iter().rev().filter(|p| is_prefix(&p.path, &err)) {
            let pick = picks.entry((p.path.clone(), p.tag)).or_insert(0);
            if *pick + 1 < p.n {
                *pick += 1;
                if p.ty.is_some() {
                    self.tried.borrow_mut().insert((p.path.clone(), *pick));
                }
                return true;
            }
        }
        false
    }

    /// Send one enum choice to a variant no run has visited yet. False when there is none left to
    /// try.
    ///
    /// One new variant per run, on top of the last run that got through: a variant that fails
    /// then costs only itself, and the walk goes back to the good choices.
    fn explore_next(&self, good: &Good) -> bool {
        let reg = self.reg.borrow();
        let mut tried = self.tried.borrow_mut();
        // innermost first: the choices inside a variant are explored before the variant changes
        for p in good.points.iter().rev() {
            let Some(ty) = p.ty else { continue };
            if let Some(v) = reg.unexplored(ty).into_iter().find(|v| !tried.contains(&(p.path.clone(), *v))) {
                tried.insert((p.path.clone(), v));
                let mut picks = good.picks.clone();
                picks.insert((p.path.clone(), p.tag), v);
                *self.picks.borrow_mut() = picks;
                return true;
            }
        }
        false
    }
}

/// The choices of the last Explore run that got through, and the choice points it met.
#[derive(Default)]
struct Good {
    picks: HashMap<(String, &'static str), usize>,
    points: Vec<Point>,
}

/// Failed runs allowed while one new variant looks for a way through.
const MAX_RETRIES: usize = 24;

/// `prefix` is `path` or one of its parents (whole segments).
fn is_prefix(prefix: &str, path: &str) -> bool {
    path == prefix || (path.starts_with(prefix) && path.as_bytes().get(prefix.len()) == Some(&b'/'))
}

/// `n` in decimal, written into `buf` (no allocation).
fn index_text(mut n: usize, buf: &mut [u8; 20]) -> &str {
    let mut at = buf.len();
    loop {
        at -= 1;
        if let Some(b) = buf.get_mut(at) {
            *b = b'0' + (n % 10) as u8;
        }
        n /= 10;
        if n == 0 || at == 0 {
            break;
        }
    }
    std::str::from_utf8(buf.get(at..).unwrap_or_default()).unwrap_or_default()
}

/// One JSON Pointer segment (RFC 6901).
fn segment(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains(['~', '/']) { s.replace('~', "~0").replace('/', "~1").into() } else { s.into() }
}

fn unexpected(v: &Value) -> de::Unexpected<'_> {
    match v {
        Value::Null => de::Unexpected::Unit,
        Value::Bool(b) => de::Unexpected::Bool(*b),
        Value::Number(n) => match (n.as_u64(), n.as_i64(), n.as_f64()) {
            (Some(u), _, _) => de::Unexpected::Unsigned(u),
            (_, Some(i), _) => de::Unexpected::Signed(i),
            (_, _, Some(f)) => de::Unexpected::Float(f),
            _ => de::Unexpected::Other("number"),
        },
        Value::String(s) => de::Unexpected::Str(s),
        Value::Array(_) => de::Unexpected::Seq,
        Value::Object(_) => de::Unexpected::Map,
    }
}

/// The deserializer at one place in the film.
pub(crate) struct Tracer<'a, 'de> {
    ctx: &'a Ctx,
    sample: Option<&'de Value>,
    path: String,
    slot: &'a RefCell<Shape>,
    /// A map key's text: JSON writes a key as a string whatever the type reads it as.
    key: Option<&'de str>,
    depth: usize,
}

impl<'a, 'de> Tracer<'a, 'de> {
    fn child<'b>(&'b self, seg: Option<&str>, sample: Option<&'de Value>, slot: &'b RefCell<Shape>) -> Tracer<'b, 'de> {
        let path = match seg {
            Some(s) => {
                let s = segment(s);
                let mut p = String::with_capacity(self.path.len() + 1 + s.len());
                p.push_str(&self.path);
                p.push('/');
                p.push_str(&s);
                p
            }
            None => self.path.clone(),
        };
        Tracer { ctx: self.ctx, sample, path, slot, key: None, depth: self.depth + 1 }
    }

    fn record(&self, shape: Shape) {
        if self.ctx.recording() {
            merge(&mut self.slot.borrow_mut(), shape);
        }
    }

    fn done<T>(&self, r: Result<T, TraceError>) -> Result<T, TraceError> {
        if r.is_err() {
            self.ctx.note_err(&self.path);
        }
        r
    }

    fn fail<T>(&self, msg: impl fmt::Display) -> Result<T, TraceError> {
        self.done(Err(TraceError(msg.to_string())))
    }

    /// Too deep a made-up value: refuse, so a choice above leaves it out.
    fn too_deep(&self) -> bool {
        self.made_up() && self.depth > MAX_DEPTH
    }

    /// The text of a map key, when this is one.
    fn key_text(&self) -> Option<&'de str> {
        self.key
    }

    /// A value made up here, not read from a film or a key.
    fn made_up(&self) -> bool {
        self.sample.is_none() && self.key.is_none()
    }

    /// A key read as something only a string can be: hand over its text.
    fn key_as_str<V: Visitor<'de>>(&self, key: &'de str, visitor: V) -> Result<V::Value, TraceError> {
        self.record(Shape::Str);
        self.done(visitor.visit_borrowed_str(key))
    }

    fn str_seed(&self) -> &'static str {
        let n = self.ctx.choose(&self.path, "str", STR_SEEDS.len(), None);
        STR_SEEDS.get(n).copied().unwrap_or("")
    }

    fn int_seed(&self) -> u64 {
        let n = self.ctx.choose(&self.path, "int", INT_SEEDS.len(), None);
        INT_SEEDS.get(n).copied().unwrap_or(0)
    }

    fn float_seed(&self) -> f64 {
        let n = self.ctx.choose(&self.path, "float", FLOAT_SEEDS.len(), None);
        FLOAT_SEEDS.get(n).copied().unwrap_or(0.0)
    }

    fn int<V: Visitor<'de>>(self, kind: Int, visitor: V) -> Result<V::Value, TraceError> {
        self.record(Shape::Int(kind));
        let r = if let Some(text) = self.key_text() {
            match kind {
                Int::U128 => text.parse::<u128>().map_err(|e| TraceError(format!("key `{text}`: {e}"))).and_then(|n| visitor.visit_u128(n)),
                Int::I128 => text.parse::<i128>().map_err(|e| TraceError(format!("key `{text}`: {e}"))).and_then(|n| visitor.visit_i128(n)),
                k if k.signed() => text.parse::<i64>().map_err(|e| TraceError(format!("key `{text}`: {e}"))).and_then(|n| visitor.visit_i64(n)),
                _ => text.parse::<u64>().map_err(|e| TraceError(format!("key `{text}`: {e}"))).and_then(|n| visitor.visit_u64(n)),
            }
        } else {
            match self.sample {
                Some(v) => {
                    if kind == Int::I64
                        && let Some(rec) = self.ctx.lean.borrow_mut().as_mut()
                    {
                        rec.i64s.push(self.path.clone());
                    }
                    int_from_json(v, kind, visitor)
                }
                None => visitor.visit_u64(self.int_seed()),
            }
        };
        self.done(r)
    }

    fn float<V: Visitor<'de>>(self, double: bool, visitor: V) -> Result<V::Value, TraceError> {
        self.record(Shape::Float);
        let r = if let Some(text) = self.key_text() {
            text.parse::<f64>().map_err(|e| TraceError(format!("key `{text}`: {e}"))).and_then(|n| visitor.visit_f64(n))
        } else {
            match self.sample {
                Some(v) if double => v.deserialize_f64(visitor).map_err(json_err),
                Some(v) => v.deserialize_f32(visitor).map_err(json_err),
                None => visitor.visit_f64(self.float_seed()),
            }
        };
        self.done(r)
    }

    fn string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        if let Some(k) = self.key {
            return self.key_as_str(k, visitor);
        }
        self.record(Shape::Str);
        let r = match self.sample {
            Some(Value::String(s)) => visitor.visit_borrowed_str(s),
            Some(v) => Err(de::Error::invalid_type(unexpected(v), &visitor)),
            None => visitor.visit_str(self.str_seed()),
        };
        self.done(r)
    }

    /// A list, or a fixed-length tuple (`fixed`). In Explore mode a list holds one made-up element
    /// (or none, when a type refuses it).
    fn seq<V: Visitor<'de>>(self, fixed: Option<usize>, visitor: V) -> Result<V::Value, TraceError> {
        if let Some(k) = self.key {
            return self.key_as_str(k, visitor);
        }
        if self.too_deep() {
            return self.fail("too deep");
        }
        let items: Vec<Option<&'de Value>> = match (self.sample, fixed) {
            (Some(Value::Array(a)), _) => a.iter().map(Some).collect(),
            (Some(v), _) => return self.done(Err(de::Error::invalid_type(unexpected(v), &visitor))),
            (None, Some(n)) => vec![None; n],
            (None, None) => {
                let path = format!("{}/0", self.path);
                if self.ctx.choose(&path, "seq", 2, None) == 0 { vec![None] } else { Vec::new() }
            }
        };
        let mut access = SeqTrace { parent: &self, items: items.into_iter(), index: 0, shapes: Vec::new() };
        let r = visitor.visit_seq(&mut access);
        let shapes = access.shapes;
        self.record(match fixed {
            Some(_) => Shape::Tuple(shapes),
            None => Shape::Seq(Box::new(shapes.into_iter().fold(Shape::Unknown, |mut a, b| {
                merge(&mut a, b);
                a
            }))),
        });
        self.done(r)
    }

    fn map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        if let Some(k) = self.key {
            return self.key_as_str(k, visitor);
        }
        if self.too_deep() {
            return self.fail("too deep");
        }
        let entries: Vec<(Option<&'de str>, Option<&'de Value>)> = match self.sample {
            Some(Value::Object(o)) => o.iter().map(|(k, v)| (Some(k.as_str()), Some(v))).collect(),
            Some(v) => return self.done(Err(de::Error::invalid_type(unexpected(v), &visitor))),
            None => {
                let path = format!("{}/*", self.path);
                if self.ctx.choose(&path, "map", 2, None) == 0 { vec![(None, None)] } else { Vec::new() }
            }
        };
        let key_slot = RefCell::new(Shape::Unknown);
        let value_slot = RefCell::new(Shape::Unknown);
        let mut access = MapTrace { parent: &self, entries: entries.into_iter(), current: None, key_slot: &key_slot, value_slot: &value_slot };
        let r = visitor.visit_map(&mut access);
        self.record(Shape::Map(Box::new(key_slot.into_inner()), Box::new(value_slot.into_inner())));
        self.done(r)
    }

    /// Enter a named type being made up; refuse a type nested in itself too often.
    fn enter(&self, ty: usize) -> Result<StackGuard<'a>, TraceError> {
        if self.made_up() {
            let mut stack = self.ctx.stack.borrow_mut();
            if stack.iter().filter(|t| **t == ty).count() > MAX_SELF_NESTING {
                drop(stack);
                return self.fail("a made-up value nested in itself");
            }
            stack.push(ty);
            return Ok(StackGuard { ctx: Some(self.ctx) });
        }
        Ok(StackGuard { ctx: None })
    }

    fn structure<V: Visitor<'de>>(self, name: &str, fields: &'static [&'static str], visitor: V) -> Result<V::Value, TraceError> {
        if let Some(k) = self.key {
            return self.key_as_str(k, visitor);
        }
        if self.too_deep() {
            return self.fail("too deep");
        }
        let ty = self.ctx.reg.borrow_mut().struct_entry(name, fields);
        self.record(Shape::Named(ty));
        let _guard = self.enter(ty)?;
        if self.made_up() {
            self.ctx.visited.borrow_mut().insert(ty);
        }
        let keys: Vec<(&'de str, Option<&'de Value>)> = match self.sample {
            Some(Value::Object(o)) => {
                self.note_unknown_keys(o, fields, name);
                let mut lean = self.ctx.lean.borrow_mut();
                match lean.as_mut() {
                    Some(rec) => {
                        rec.structs.push((self.path.clone(), ty));
                        rec.named_keys.insert(self.path.clone());
                        if !rec.hide_by_type.contains_key(&ty) {
                            let key = self.ctx.reg.borrow().types.get(ty).map(|t| t.key.clone()).unwrap_or_default();
                            let hidden = fields.iter().copied().filter(|f| rec.hide.contains(&(key.clone(), (*f).to_string()))).collect();
                            rec.hide_by_type.insert(ty, hidden);
                        }
                        let hide = rec.hide_by_type.get(&ty).map_or(&[][..], Vec::as_slice);
                        let mut keep = Vec::with_capacity(o.len());
                        for (k, v) in o {
                            match hide.iter().find(|f| **f == k.as_str()) {
                                Some(f) => rec.hidden.push((self.path.clone(), ty, f)),
                                None => keep.push((k.as_str(), Some(v))),
                            }
                        }
                        keep
                    }
                    None => o.iter().map(|(k, v)| (k.as_str(), Some(v))).collect(),
                }
            }
            Some(Value::Array(_)) => return self.seq(Some(fields.len()), visitor),
            Some(v) => return self.done(Err(de::Error::invalid_type(unexpected(v), &visitor))),
            None => fields
                .iter()
                .filter(|f| !self.ctx.reg.borrow().is_alias(ty, f) && self.ctx.skip.get() != Some((ty, **f)))
                .filter(|f| self.ctx.choose(&format!("{}/{}", self.path, segment(f)), "field", 2, None) == 0)
                .map(|f| (*f, None))
                .collect(),
        };
        let mut access = StructTrace { parent: &self, ty, fields, keys: keys.into_iter(), current: None };
        let r = visitor.visit_map(&mut access);
        if let Err(e) = &r
            && self.made_up()
            && let Some(field) = e.0.strip_prefix("duplicate field `").and_then(|rest| rest.split('`').next())
            && self.ctx.reg.borrow_mut().learn_alias(ty, field)
        {
            self.ctx.learned.set(true);
        }
        self.done(r)
    }

    fn note_unknown_keys(&self, o: &Map<String, Value>, fields: &'static [&'static str], name: &str) {
        for k in o.keys().filter(|k| !fields.contains(&k.as_str())) {
            self.ctx.warn(format!("{}/{}", self.path, segment(k)), format!("`{k}` is not a field of {name}: the editor ignores it"));
        }
    }

    fn enumeration<V: Visitor<'de>>(self, name: &str, variants: &'static [&'static str], visitor: V) -> Result<V::Value, TraceError> {
        if self.too_deep() {
            return self.fail("too deep");
        }
        let ty = self.ctx.reg.borrow_mut().enum_entry(name, variants);
        self.record(Shape::Named(ty));
        let _guard = self.enter(ty)?;
        let (variant, content): (&'de str, Option<&'de Value>) = match self.sample {
            Some(Value::String(s)) => (s.as_str(), None),
            Some(Value::Object(o)) if o.len() == 1 => match o.iter().next() {
                Some((k, v)) => {
                    if let Some(rec) = self.ctx.lean.borrow_mut().as_mut() {
                        rec.named_keys.insert(self.path.clone());
                    }
                    (k.as_str(), Some(v))
                }
                None => return self.fail("an empty object is not a variant"),
            },
            Some(v) => return self.fail(format!("expected a variant of {name} (a name, or an object with one key), found {}", unexpected(v))),
            None => {
                let i = self.ctx.choose(&self.path, "enum", variants.len(), Some(ty));
                match variants.get(i) {
                    Some(v) => (*v, None),
                    None => return self.fail(format!("{name} has no variants")),
                }
            }
        };
        let index = variants.iter().position(|v| *v == variant);
        let r = visitor.visit_enum(EnumTrace { parent: &self, ty, index, variant, content, name });
        self.done(r)
    }

    fn any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.record(Shape::Any);
        let r = match self.sample {
            _ if self.key.is_some() => visitor.visit_borrowed_str(self.key.unwrap_or_default()),
            Some(v) => v.deserialize_any(visitor).map_err(json_err),
            None => match self.ctx.choose(&self.path, "any", 5, None) {
                0 => visitor.visit_unit(),
                1 => visitor.visit_map(de::value::MapDeserializer::new(std::iter::empty::<(String, String)>())),
                2 => visitor.visit_seq(de::value::SeqDeserializer::new(std::iter::empty::<String>())),
                3 => visitor.visit_str(self.str_seed()),
                _ => visitor.visit_u64(0),
            },
        };
        self.done(r)
    }
}

fn int_from_json<'de, V: Visitor<'de>>(v: &'de Value, kind: Int, visitor: V) -> Result<V::Value, TraceError> {
    let r = match kind {
        Int::U8 => v.deserialize_u8(visitor),
        Int::U16 => v.deserialize_u16(visitor),
        Int::U32 => v.deserialize_u32(visitor),
        Int::U64 => v.deserialize_u64(visitor),
        Int::U128 => v.deserialize_u128(visitor),
        Int::I8 => v.deserialize_i8(visitor),
        Int::I16 => v.deserialize_i16(visitor),
        Int::I32 => v.deserialize_i32(visitor),
        Int::I64 => v.deserialize_i64(visitor),
        Int::I128 => v.deserialize_i128(visitor),
    };
    r.map_err(json_err)
}

/// Pops a named type off the made-up stack when its value is done.
struct StackGuard<'a> {
    ctx: Option<&'a Ctx>,
}

impl Drop for StackGuard<'_> {
    fn drop(&mut self) {
        if let Some(ctx) = self.ctx {
            ctx.stack.borrow_mut().pop();
        }
    }
}

macro_rules! ints {
    ($($method:ident => $kind:expr),* $(,)?) => {
        $(fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
            self.int($kind, visitor)
        })*
    };
}

impl<'de> de::Deserializer<'de> for Tracer<'_, 'de> {
    type Error = TraceError;

    ints!(
        deserialize_u8 => Int::U8,
        deserialize_u16 => Int::U16,
        deserialize_u32 => Int::U32,
        deserialize_u64 => Int::U64,
        deserialize_u128 => Int::U128,
        deserialize_i8 => Int::I8,
        deserialize_i16 => Int::I16,
        deserialize_i32 => Int::I32,
        deserialize_i64 => Int::I64,
        deserialize_i128 => Int::I128,
    );

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.any(visitor)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.record(Shape::Bool);
        let r = match (self.key_text(), self.sample) {
            (Some(text), _) => text.parse::<bool>().map_err(|e| TraceError(format!("key `{text}`: {e}"))).and_then(|b| visitor.visit_bool(b)),
            (None, Some(v)) => v.deserialize_bool(visitor).map_err(json_err),
            (None, None) => visitor.visit_bool(false),
        };
        self.done(r)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.float(false, visitor)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.float(true, visitor)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        if let Some(k) = self.key {
            return self.key_as_str(k, visitor);
        }
        self.record(Shape::Str);
        let r = match self.sample {
            Some(v) => v.deserialize_char(visitor).map_err(json_err),
            None => visitor.visit_char('a'),
        };
        self.done(r)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.string(visitor)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.string(visitor)
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.string(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        if let Some(k) = self.key {
            return self.key_as_str(k, visitor);
        }
        self.record(Shape::Bytes);
        let r = match self.sample {
            Some(v) => v.deserialize_bytes(visitor).map_err(json_err),
            None => visitor.visit_bytes(&[]),
        };
        self.done(r)
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        if self.too_deep() {
            return self.fail("too deep");
        }
        let inner = RefCell::new(Shape::Unknown);
        let r = match self.sample {
            _ if self.key.is_some() => {
                let mut child = self.child(None, None, &inner);
                child.key = self.key;
                visitor.visit_some(child)
            }
            Some(Value::Null) if !self.ctx.exploring() => visitor.visit_none(),
            Some(v) if !matches!(v, Value::Null) => visitor.visit_some(self.child(None, Some(v), &inner)),
            _ => {
                if self.ctx.exploring() && self.ctx.choose(&self.path, "option", 2, None) == 0 {
                    visitor.visit_some(self.child(None, None, &inner))
                } else {
                    visitor.visit_none()
                }
            }
        };
        self.record(Shape::Option(Box::new(inner.into_inner())));
        self.done(r)
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.record(Shape::Unit);
        let r = match self.sample {
            Some(v) => v.deserialize_unit(visitor).map_err(json_err),
            None => visitor.visit_unit(),
        };
        self.done(r)
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(self, name: &'static str, visitor: V) -> Result<V::Value, TraceError> {
        let ty = self.ctx.reg.borrow_mut().entry("unit", name, &[], || Kind::UnitStruct);
        self.record(Shape::Named(ty));
        let r = match self.sample {
            Some(v) => v.deserialize_unit(visitor).map_err(json_err),
            None => visitor.visit_unit(),
        };
        self.done(r)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(self, name: &'static str, visitor: V) -> Result<V::Value, TraceError> {
        let ty = self.ctx.reg.borrow_mut().entry("newtype", name, &[], || Kind::Newtype(Shape::Unknown));
        self.record(Shape::Named(ty));
        let inner = RefCell::new(Shape::Unknown);
        let mut child = self.child(None, self.sample, &inner);
        child.key = self.key;
        let r = visitor.visit_newtype_struct(child);
        if self.ctx.recording() {
            self.ctx.reg.borrow_mut().merge_inner(ty, inner.into_inner());
        }
        self.done(r)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.seq(None, visitor)
    }

    fn deserialize_tuple<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, TraceError> {
        self.seq(Some(len), visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(self, name: &'static str, len: usize, visitor: V) -> Result<V::Value, TraceError> {
        let ty = self.ctx.reg.borrow_mut().entry("tuple", name, &[], || Kind::TupleStruct(Shape::Unknown));
        self.record(Shape::Named(ty));
        let inner = RefCell::new(Shape::Unknown);
        let r = self.child(None, self.sample, &inner).seq(Some(len), visitor);
        if self.ctx.recording() {
            self.ctx.reg.borrow_mut().merge_inner(ty, inner.into_inner());
        }
        self.done(r)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.map(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(self, name: &'static str, fields: &'static [&'static str], visitor: V) -> Result<V::Value, TraceError> {
        self.structure(name, fields, visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(self, name: &'static str, variants: &'static [&'static str], visitor: V) -> Result<V::Value, TraceError> {
        if let Some(text) = self.key_text() {
            // A map key that is an enum: its bare variant name.
            let ty = self.ctx.reg.borrow_mut().enum_entry(name, variants);
            self.record(Shape::Named(ty));
            if let Some(i) = variants.iter().position(|v| *v == text)
                && self.ctx.recording()
            {
                self.ctx.reg.borrow_mut().note_variant(ty, i, true, Shape::Unknown);
            }
            let r = visitor.visit_enum(IntoDeserializer::<TraceError>::into_deserializer(text));
            return self.done(r);
        }
        self.enumeration(name, variants, visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        visitor.visit_unit()
    }
}

/// Read one value with `seed` at `t`'s place. A type that checks a value after reading it (a colour
/// must look like `#RRGGBB`) fails after the tracer returned, so the place is noted here too.
fn seeded<'de, S: DeserializeSeed<'de>>(seed: S, t: Tracer<'_, 'de>) -> Result<S::Value, TraceError> {
    let (ctx, path) = (t.ctx, t.path.clone());
    let r = seed.deserialize(t);
    if r.is_err() {
        ctx.note_err(&path);
    }
    r
}

struct SeqTrace<'p, 'a, 'de> {
    parent: &'p Tracer<'a, 'de>,
    items: std::vec::IntoIter<Option<&'de Value>>,
    index: usize,
    shapes: Vec<Shape>,
}

impl<'de> SeqAccess<'de> for &mut SeqTrace<'_, '_, 'de> {
    type Error = TraceError;

    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, TraceError> {
        let Some(sample) = self.items.next() else { return Ok(None) };
        let slot = RefCell::new(Shape::Unknown);
        let mut digits = [0u8; 20];
        let seg = index_text(self.index, &mut digits);
        self.index += 1;
        let r = seeded(seed, self.parent.child(Some(seg), sample, &slot));
        self.shapes.push(slot.into_inner());
        r.map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.items.len())
    }
}

struct MapTrace<'p, 'a, 'de> {
    parent: &'p Tracer<'a, 'de>,
    entries: std::vec::IntoIter<(Option<&'de str>, Option<&'de Value>)>,
    /// The entry whose key was just read: its path segment and value.
    current: Option<(String, Option<&'de Value>)>,
    key_slot: &'p RefCell<Shape>,
    value_slot: &'p RefCell<Shape>,
}

impl<'de> MapAccess<'de> for &mut MapTrace<'_, '_, 'de> {
    type Error = TraceError;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, TraceError> {
        let Some((key, value)) = self.entries.next() else { return Ok(None) };
        let seg = key.unwrap_or("*").to_string();
        let slot = RefCell::new(Shape::Unknown);
        let r = match key {
            Some(k) => {
                let mut t = self.parent.child(Some(&seg), None, &slot);
                t.key = Some(k);
                seeded(seed, t)
            }
            None => {
                let t = self.parent.child(Some(&format!("{seg}/@key")), None, &slot);
                seeded(seed, t)
            }
        };
        merge(&mut self.key_slot.borrow_mut(), slot.into_inner());
        self.current = Some((seg, value));
        r.map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, TraceError> {
        let (seg, value) = self.current.take().unwrap_or_else(|| ("*".to_string(), None));
        let slot = RefCell::new(Shape::Unknown);
        let r = seeded(seed, self.parent.child(Some(&seg), value, &slot));
        merge(&mut self.value_slot.borrow_mut(), slot.into_inner());
        r
    }
}

struct StructTrace<'p, 'a, 'de> {
    parent: &'p Tracer<'a, 'de>,
    ty: usize,
    fields: &'static [&'static str],
    keys: std::vec::IntoIter<(&'de str, Option<&'de Value>)>,
    current: Option<(&'de str, Option<&'de Value>)>,
}

impl<'de> MapAccess<'de> for &mut StructTrace<'_, '_, 'de> {
    type Error = TraceError;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, TraceError> {
        let Some((key, value)) = self.keys.next() else { return Ok(None) };
        self.current = Some((key, value));
        seed.deserialize(IntoDeserializer::<TraceError>::into_deserializer(key)).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, TraceError> {
        let Some((key, value)) = self.current.take() else { return Err(TraceError("a value without a key".into())) };
        let slot = RefCell::new(Shape::Unknown);
        let r = seeded(seed, self.parent.child(Some(key), value, &slot));
        if self.parent.ctx.recording()
            && let Some(i) = self.fields.iter().position(|f| *f == key)
        {
            self.parent.ctx.reg.borrow_mut().merge_field(self.ty, i, slot.into_inner());
        }
        r
    }
}

struct EnumTrace<'p, 'a, 'de> {
    parent: &'p Tracer<'a, 'de>,
    ty: usize,
    index: Option<usize>,
    variant: &'de str,
    content: Option<&'de Value>,
    name: &'p str,
}

impl<'de, 'p, 'a> EnumAccess<'de> for EnumTrace<'p, 'a, 'de> {
    type Error = TraceError;
    type Variant = Self;

    fn variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<(S::Value, Self), TraceError> {
        let v = seed.deserialize(IntoDeserializer::<TraceError>::into_deserializer(self.variant))?;
        Ok((v, self))
    }
}

impl<'de> EnumTrace<'_, '_, 'de> {
    fn note(&self, unit: bool, shape: Shape) {
        if self.parent.ctx.recording()
            && let Some(i) = self.index
        {
            self.parent.ctx.reg.borrow_mut().note_variant(self.ty, i, unit, shape);
        }
    }

    /// The variant's content in Explore mode is made up; from a sample it is the one key's value.
    fn content_tracer<'b>(&'b self, slot: &'b RefCell<Shape>) -> Tracer<'b, 'de> {
        self.parent.child(Some(self.variant), self.content, slot)
    }
}

impl<'de> VariantAccess<'de> for EnumTrace<'_, '_, 'de> {
    type Error = TraceError;

    fn unit_variant(self) -> Result<(), TraceError> {
        self.note(true, Shape::Unknown);
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, TraceError> {
        let slot = RefCell::new(Shape::Unknown);
        let r = seeded(seed, self.content_tracer(&slot));
        self.note(false, slot.into_inner());
        r
    }

    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, TraceError> {
        let slot = RefCell::new(Shape::Unknown);
        let r = self.content_tracer(&slot).seq(Some(len), visitor);
        self.note(false, slot.into_inner());
        r
    }

    fn struct_variant<V: Visitor<'de>>(self, fields: &'static [&'static str], visitor: V) -> Result<V::Value, TraceError> {
        let slot = RefCell::new(Shape::Unknown);
        let name = format!("{}.{}", self.name, self.variant);
        let r = self.content_tracer(&slot).structure(&name, fields, visitor);
        self.note(false, slot.into_inner());
        r
    }
}

/// The root of a walk over `doc` (or over nothing, in Explore mode).
fn root<'a, 'de>(ctx: &'a Ctx, doc: Option<&'de Value>, slot: &'a RefCell<Shape>) -> Tracer<'a, 'de> {
    Tracer { ctx, sample: doc, path: String::new(), slot, key: None, depth: 0 }
}

/// Read `doc` as `T`, keeping the path: on failure, the JSON Pointer of the innermost value that
/// did not read, and the type's own message.
pub(crate) fn walk<'de, T: de::Deserialize<'de>>(ctx: &Ctx, doc: &'de Value) -> Result<(T, Shape), (String, String)> {
    ctx.reset_run();
    let slot = RefCell::new(Shape::Unknown);
    let r = T::deserialize(root(ctx, Some(doc), &slot));
    match r {
        Ok(v) => Ok((v, slot.into_inner())),
        Err(e) => Err((ctx.err_path.borrow().clone().unwrap_or_default(), e.0)),
    }
}

/// What an Explore walk did.
#[derive(Debug, Default)]
pub(crate) struct Explored {
    pub root: Shape,
    pub runs: usize,
    /// A run got through (else the shapes hold only what the runs reached).
    pub finished: bool,
}

/// Make up `T` again and again, each run going a way no run went before, until every variant
/// reached has been visited or `max_runs` is spent. Then leave out each field of each struct in
/// turn, on choices that got through, to learn which fields the reader cannot do without.
pub(crate) fn explore<T: DeserializeOwned>(ctx: &Ctx, max_runs: usize) -> Explored {
    let mode = ctx.mode.get();
    ctx.set_mode(Mode::Explore);
    ctx.picks.borrow_mut().clear();
    ctx.tried.borrow_mut().clear();
    let mut out = Explored::default();
    let mut good: Option<Good> = None;
    let mut goods: Vec<Picks> = Vec::new();
    // struct type -> the choices of a run that got through and made it up
    let mut witness: BTreeMap<usize, usize> = BTreeMap::new();
    let mut retries = 0;
    while out.runs < max_runs {
        out.runs += 1;
        let r = run_once::<T>(ctx, &mut out.root);
        let more = match (r, &good) {
            (Ok(()), _) => {
                retries = 0;
                let g = Good { picks: ctx.picks.borrow().clone(), points: std::mem::take(&mut *ctx.points.borrow_mut()) };
                for ty in ctx.visited.borrow().iter() {
                    witness.entry(*ty).or_insert(goods.len());
                }
                goods.push(g.picks.clone());
                let more = ctx.explore_next(&g);
                good = Some(g);
                more
            }
            (Err(_), _) if ctx.learned.replace(false) => true,
            (Err(_), None) => ctx.advance_after_error(),
            (Err(_), Some(g)) => {
                retries += 1;
                (retries <= MAX_RETRIES && ctx.advance_after_error()) || {
                    retries = 0;
                    ctx.explore_next(g)
                }
            }
        };
        if !more {
            break;
        }
    }
    out.finished = good.is_some();
    out.runs += probe_required::<T>(ctx, &goods, &witness, &mut out.root, max_runs);
    ctx.set_mode(mode);
    out
}

type Picks = HashMap<(String, &'static str), usize>;

/// One made-up run on the current choices.
fn run_once<T: DeserializeOwned>(ctx: &Ctx, root_shape: &mut Shape) -> Result<(), TraceError> {
    ctx.reset_run();
    let slot = RefCell::new(Shape::Unknown);
    let r = T::deserialize(root(ctx, None, &slot)).map(|_| ());
    merge(root_shape, slot.into_inner());
    r
}

/// For each struct a run got through with, rerun those choices without one of its fields: the
/// field is required when serde then says it is missing. Returns the runs spent.
fn probe_required<T: DeserializeOwned>(ctx: &Ctx, goods: &[Picks], witness: &BTreeMap<usize, usize>, root_shape: &mut Shape, budget: usize) -> usize {
    let mut runs = 0;
    for (&ty, &gi) in witness {
        let Some(picks) = goods.get(gi) else { continue };
        let fields = ctx.reg.borrow().own_fields(ty);
        for field in fields {
            if runs >= budget {
                break;
            }
            runs += 1;
            *ctx.picks.borrow_mut() = picks.clone();
            ctx.skip.set(Some((ty, field)));
            let missing = format!("missing field `{field}`");
            let required = matches!(run_once::<T>(ctx, root_shape), Err(e) if e.0 == missing);
            ctx.reg.borrow_mut().set_required(ty, field, required);
        }
    }
    ctx.skip.set(None);
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct Clip {
        start: u64,
        #[serde(default)]
        label: Option<String>,
        kind: ClipKind,
    }

    #[derive(Deserialize)]
    #[allow(dead_code)]
    enum ClipKind {
        Gap,
        Media { file: String },
        Title(String),
    }

    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct Film {
        clips: Vec<Clip>,
        colours: std::collections::BTreeMap<u64, Hex>,
    }

    /// Refuses anything that is not `#` and six more characters, like the film's colours.
    #[allow(dead_code)]
    struct Hex(String);

    impl<'de> Deserialize<'de> for Hex {
        fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            let s = String::deserialize(d)?;
            if s.len() == 7 && s.starts_with('#') { Ok(Hex(s)) } else { Err(de::Error::custom("expected #RRGGBB")) }
        }
    }

    #[test]
    fn a_wrong_value_is_reported_at_its_path() {
        let doc = serde_json::json!({"clips": [{"start": 1, "kind": "Gap"}, {"start": "x", "kind": "Gap"}], "colours": {}});
        let ctx = Ctx::new(Mode::Validate);
        let Err((path, msg)) = walk::<Film>(&ctx, &doc) else { panic!("a string start must not read") };
        assert_eq!(path, "/clips/1/start");
        assert!(msg.contains("invalid type"), "{msg}");
    }

    #[test]
    fn a_refused_key_and_a_missing_field_name_their_places() {
        let ctx = Ctx::new(Mode::Validate);
        let doc = serde_json::json!({"clips": [], "colours": {"3": "red"}});
        let Err((path, _)) = walk::<Film>(&ctx, &doc) else { panic!("`red` is not a colour") };
        assert_eq!(path, "/colours/3");
        let doc = serde_json::json!({"clips": [{"kind": "Gap"}], "colours": {}});
        let Err((path, msg)) = walk::<Film>(&ctx, &doc) else { panic!("start is required") };
        assert_eq!(path, "/clips/0");
        assert!(msg.contains("start"), "{msg}");
    }

    #[test]
    fn a_key_no_field_reads_is_a_warning_not_an_error() {
        let ctx = Ctx::new(Mode::Validate);
        let doc = serde_json::json!({"clips": [{"start": 0, "strat": 4, "kind": "Gap"}], "colours": {}});
        assert!(walk::<Film>(&ctx, &doc).is_ok());
        let w = ctx.warnings.borrow();
        assert!(w.iter().any(|(p, _)| p == "/clips/0/strat"), "{w:?}");
    }

    #[test]
    fn exploring_reaches_every_variant_and_gets_past_a_picky_type() {
        let ctx = Ctx::new(Mode::Explore);
        let out = explore::<Film>(&ctx, 200);
        assert!(out.finished, "{out:?}");
        let reg = ctx.reg.borrow();
        let kinds = reg.types.iter().find(|t| t.name == "ClipKind").map(|t| &t.kind);
        let Some(Kind::Enum(vs)) = kinds else { panic!("ClipKind was not reached") };
        assert!(vs.iter().all(|v| v.seen), "{vs:?}");
        let hex = reg.types.iter().find(|t| t.name == "Film").map(|t| &t.kind);
        let Some(Kind::Struct(film)) = hex else { panic!("Film was not reached") };
        let colours = film.fields.iter().find(|f| f.name == "colours").map(|f| &f.shape);
        assert!(matches!(colours, Some(Shape::Map(k, v)) if **k == Shape::Int(Int::U64) && **v == Shape::Str), "{colours:?}");
    }

    /// Old films wrote `pos`; the field is `start` now.
    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct Marker {
        #[serde(alias = "pos")]
        start: u64,
        #[serde(default)]
        note: String,
        colour: Option<Hex>,
    }

    #[test]
    fn exploring_learns_which_fields_the_reader_needs_and_which_names_are_aliases() {
        let ctx = Ctx::new(Mode::Explore);
        assert!(explore::<Marker>(&ctx, 200).finished);
        let reg = ctx.reg.borrow();
        let Some(Kind::Struct(m)) = reg.types.iter().find(|t| t.name == "Marker").map(|t| &t.kind) else { panic!("Marker was not reached") };
        let required: Vec<&str> = m.fields.iter().filter(|f| f.required).map(|f| f.name).collect();
        assert_eq!(required, ["start"], "a default and an option are not required");
        assert_eq!(m.aliases, [("pos", "start")]);
    }
}
