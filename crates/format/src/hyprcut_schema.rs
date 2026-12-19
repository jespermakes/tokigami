// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork: the film file's JSON Schema, made from the Rust types, and a check that says what
//! in a film does not read and where (`tokigami-cli schema`, `tokigami-cli validate`).
//!
//! Nothing here writes a film. [`validate`] reads one the way the editor does and reports;
//! [`film_schema`] describes the file for agents and other tools.
//!
//! - **Where the schema comes from.** The film types derive serde and nothing else, and many come
//!   from craft-libs, so a schema derive would touch hundreds of types we do not own.
//!   [`crate::hyprcut_schema_trace`] instead asks the types themselves: it plays deserializer and
//!   writes down every struct, field, variant, list and option they ask for. Upstream adds a field,
//!   the next build's schema has it, with nobody editing a schema by hand.
//! - **What `required` means.** serde does not say which fields have a default, so the walk asks:
//!   it makes up a film that reads, leaves one field out, and reads again. A field is required when
//!   the reader then says it is missing. The list is what the editor cannot do without, no more.
//! - **What `validate` trusts.** The editor's own reader ([`crate::decode`]) decides whether a film
//!   opens. The traced walk adds where: the JSON Pointer of the value that did not read, and keys no
//!   field reads (a typo an agent made, which the editor would silently drop). The check is never
//!   stricter than the reader: when the walk refuses a film the reader takes, that is a warning.

use crate::hyprcut_schema_trace::{self as trace, Ctx, Int, Kind, Mode, Named, Registry, Shape, StructDef};
use craft_fcproj_format::EnvelopeIn;
use filmcraft_project::{Project, ProjectView};
use serde_json::{Map, Value, json};

/// Most Explore runs per root type. The film types settle in a few hundred.
const MAX_RUNS: usize = 4000;
/// How map keys that are numbers look in JSON (item ids).
pub const INT_KEY_PATTERN: &str = "^-?[0-9]+$";

/// One thing wrong, or worth knowing, at one place in a film.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// JSON Pointer (RFC 6901) into the film, as upgraded to this build's schema. Empty for the
    /// whole file.
    pub path: String,
    pub message: String,
}

/// What [`validate`] found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// The schema version the file says it has.
    pub schema_version: Option<u32>,
    /// The editor upgrades this film from an older schema on open; paths are into the upgraded film.
    pub upgraded_from: Option<u32>,
    /// The editor does not open the film.
    pub errors: Vec<Problem>,
    /// The film opens, but something in it is lost or ignored.
    pub warnings: Vec<Problem>,
    /// Warnings past the first ones, only counted.
    pub more_warnings: usize,
}

impl Report {
    /// The editor opens the film.
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn to_json(&self) -> Value {
        let list = |ps: &[Problem]| ps.iter().map(|p| json!({"path": p.path, "message": p.message})).collect::<Vec<_>>();
        json!({
            "ok": self.ok(),
            "schemaVersion": self.schema_version,
            "upgradedFrom": self.upgraded_from,
            "errors": list(&self.errors),
            "warnings": list(&self.warnings),
            "moreWarnings": self.more_warnings,
        })
    }

    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.errors.push(Problem { path: path.into(), message: message.into() });
    }

    fn warn(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.warnings.push(Problem { path: path.into(), message: message.into() });
    }
}

/// The envelope keys the envelope type does not read itself (the version probe does).
const HEADER_KEYS: &[&str] = &["/format", "/schema_version"];

/// Read a film file the way the editor does and say what is wrong and where.
pub fn validate(bytes: &[u8]) -> Report {
    let mut report = Report::default();
    // a lean .tokigami is checked as the FilmCraft film it reads as (paths are into that film)
    let lean = match crate::hyprcut_lean::expand_if_lean(bytes) {
        Ok(l) => l,
        Err(e) => {
            report.error("", e.to_string());
            return report;
        }
    };
    let bytes = lean.as_deref().unwrap_or(bytes);
    let Some(doc) = upgraded(bytes, &mut report) else { return report };
    let ctx = Ctx::new(Mode::Validate);
    let walked = trace::walk::<EnvelopeIn<Project>>(&ctx, &doc).map(|_| ());
    for (path, message) in ctx.warnings.borrow().iter().filter(|(p, _)| !HEADER_KEYS.contains(&p.as_str())) {
        report.warn(path.clone(), message.clone());
    }
    report.more_warnings = ctx.more_warnings.get();
    check_view(&doc, &mut report);
    match (walked, crate::decode(bytes)) {
        (Err((path, message)), Err(_)) => report.error(path, message),
        (Err((path, message)), Ok(_)) => report.warn(path, format!("the checker could not follow this value ({message}), but the editor reads the film")),
        (Ok(()), Err(e)) => report.error("/project", e.to_string()),
        (Ok(()), Ok(_)) => {}
    }
    report
}

/// The film as JSON in this build's schema, or `None` with the reason in `report`.
fn upgraded(bytes: &[u8], report: &mut Report) -> Option<Value> {
    if bytes.len() as u64 > crate::MAX_PROJECT_BYTES {
        report.error("", format!("the file is {} bytes, over the {} byte limit", bytes.len(), crate::MAX_PROJECT_BYTES));
        return None;
    }
    let doc: Value = match serde_json::from_slice(bytes) {
        Ok(d) => d,
        Err(e) => {
            report.error("", format!("not JSON: {e}"));
            return None;
        }
    };
    let found = match crate::detect_version(&doc) {
        Ok(v) => v,
        Err(e) => {
            report.error("", e.to_string());
            return None;
        }
    };
    report.schema_version = Some(found);
    if found < crate::SCHEMA_VERSION {
        report.upgraded_from = Some(found);
    }
    match crate::migrate_with(crate::MIGRATIONS, doc, found) {
        Ok(d) => Some(d),
        Err(e) => {
            report.error("", e.to_string());
            None
        }
    }
}

/// The editor's view (open tabs, zoom) is dropped, not refused, when it does not read.
fn check_view(doc: &Value, report: &mut Report) {
    let Some(view) = doc.get("view").filter(|v| !v.is_null()) else { return };
    let ctx = Ctx::new(Mode::Validate);
    if let Err((path, message)) = trace::walk::<ProjectView>(&ctx, view) {
        report.warn(format!("/view{path}"), format!("{message}: the film opens without its saved tabs and zoom"));
    }
    for (path, message) in ctx.warnings.borrow().iter() {
        report.warn(format!("/view{path}"), message.clone());
    }
}

/// What went into a schema.
#[derive(Clone, Debug, Default)]
pub struct SchemaStats {
    /// Made-up films walked through the types.
    pub runs: usize,
    pub types: usize,
}

/// The JSON Schema (2020-12) of a film file, from the Rust types of this build. No film is needed:
/// the walk makes up its own.
pub fn film_schema() -> Result<(Value, SchemaStats), String> {
    let ctx = Ctx::new(Mode::Explore);
    let env = trace::explore::<EnvelopeIn<Project>>(&ctx, MAX_RUNS);
    let view = trace::explore::<ProjectView>(&ctx, MAX_RUNS);
    if !env.finished {
        return Err("no made-up film got through the reader; the schema would be partial".into());
    }
    let reg = ctx.reg.borrow();
    let stats = SchemaStats { runs: env.runs + view.runs, types: reg.types.len() };
    let emit = Emit::new(&reg);
    let Shape::Named(env_ty) = env.root else { return Err("the film envelope was not reached".into()) };
    let mut root = emit.named(env_ty);
    let props = root.get_mut("properties").and_then(Value::as_object_mut).ok_or("the film envelope is not a struct")?;
    props.insert("format".into(), json!({"const": crate::FORMAT_ID}));
    props.insert(
        "schema_version".into(),
        json!({"const": crate::SCHEMA_VERSION, "description": "The schema version this build writes; older films are upgraded on open."}),
    );
    props.insert("view".into(), json!({"anyOf": [emit.shape(&view.root), {"type": "null"}], "description": "What was open in the editor. Dropped, not refused, when it does not read."}));
    // Films from before the envelope carried `format` upgrade without it; the reader does not ask.
    root["required"] = json!(["schema_version", "project"]);
    let mut doc = Map::new();
    doc.insert("$schema".into(), json!("https://json-schema.org/draft/2020-12/schema"));
    doc.insert("title".into(), json!("Tokigami film"));
    doc.insert(
        "description".into(),
        json!(format!(
            "A film file (.tokigami or .fcproj), schema version {}. Generated from the Rust types of this build by walking them; `required` lists the fields the reader cannot do without. Times are ticks: 254016000000 per second.",
            crate::SCHEMA_VERSION
        )),
    );
    if let Value::Object(mut r) = root {
        r.remove("title"); // the envelope type's own name; the file has the title above
        doc.extend(r);
    }
    doc.insert("$defs".into(), emit.defs(env_ty));
    Ok((Value::Object(doc), stats))
}

/// Turns recorded shapes into JSON Schema.
struct Emit<'r> {
    reg: &'r Registry,
    names: Vec<String>,
}

impl<'r> Emit<'r> {
    fn new(reg: &'r Registry) -> Self {
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let names = reg
            .types
            .iter()
            .map(|t| {
                let n = seen.entry(t.name.clone()).or_insert(0);
                *n += 1;
                if *n == 1 { t.name.clone() } else { format!("{}_{n}", t.name) }
            })
            .collect();
        Emit { reg, names }
    }

    fn defs(&self, skip: usize) -> Value {
        let mut defs = Map::new();
        for (i, name) in self.names.iter().enumerate().filter(|(i, _)| *i != skip) {
            defs.insert(name.clone(), self.named(i));
        }
        Value::Object(defs)
    }

    fn reference(&self, ty: usize) -> Value {
        match self.names.get(ty) {
            Some(n) => json!({"$ref": format!("#/$defs/{}", n.replace('~', "~0").replace('/', "~1"))}),
            None => json!({}),
        }
    }

    fn shape(&self, s: &Shape) -> Value {
        match s {
            Shape::Unknown | Shape::Any => json!({}),
            Shape::Bool => json!({"type": "boolean"}),
            Shape::Int(k) => int(*k),
            Shape::Float => json!({"type": "number"}),
            Shape::Str => json!({"type": "string"}),
            Shape::Bytes => json!({"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 255}}),
            Shape::Unit => json!({"type": "null"}),
            Shape::Option(inner) => json!({"anyOf": [self.shape(inner), {"type": "null"}]}),
            Shape::Seq(item) => json!({"type": "array", "items": self.shape(item)}),
            Shape::Tuple(items) => self.tuple(items),
            Shape::Map(k, v) => self.map(k, v),
            Shape::Named(ty) => self.reference(*ty),
        }
    }

    fn tuple(&self, items: &[Shape]) -> Value {
        let n = items.len();
        json!({"type": "array", "prefixItems": items.iter().map(|s| self.shape(s)).collect::<Vec<_>>(), "minItems": n, "maxItems": n})
    }

    fn map(&self, key: &Shape, value: &Shape) -> Value {
        let mut m = json!({"type": "object", "additionalProperties": self.shape(value)});
        match self.key_kind(key) {
            KeyKind::Int => m["propertyNames"] = json!({"pattern": INT_KEY_PATTERN}),
            KeyKind::Names(names) => m["propertyNames"] = json!({"enum": names}),
            KeyKind::Text => {}
        }
        m
    }

    fn key_kind(&self, key: &Shape) -> KeyKind {
        match key {
            Shape::Int(_) => KeyKind::Int,
            Shape::Named(ty) => match self.reg.types.get(*ty).map(|t| &t.kind) {
                Some(Kind::Newtype(inner)) => self.key_kind(inner),
                Some(Kind::Enum(vs)) if vs.iter().all(|v| v.unit || !v.seen) => KeyKind::Names(vs.iter().map(|v| v.name).collect()),
                _ => KeyKind::Text,
            },
            _ => KeyKind::Text,
        }
    }

    fn named(&self, ty: usize) -> Value {
        let Some(Named { name, kind, .. }) = self.reg.types.get(ty) else { return json!({}) };
        let mut v = match kind {
            Kind::Struct(def) => self.structure(def),
            Kind::Newtype(inner) | Kind::TupleStruct(inner) => self.shape(inner),
            Kind::UnitStruct => json!({"type": "null"}),
            Kind::Enum(vs) => self.enumeration(vs),
        };
        if let Value::Object(o) = &mut v {
            o.insert("title".into(), json!(name));
        }
        v
    }

    fn structure(&self, def: &StructDef) -> Value {
        let mut props = Map::new();
        let mut required = Vec::new();
        for f in &def.fields {
            if let Some((_, primary)) = def.aliases.iter().find(|(a, _)| *a == f.name) {
                let shape = def.fields.iter().find(|p| p.name == *primary).map_or(Shape::Unknown, |p| p.shape.clone());
                let mut s = self.shape(&shape);
                if let Value::Object(o) = &mut s {
                    o.insert("description".into(), json!(format!("Another name for `{primary}`, read from older films. Write `{primary}`.")));
                }
                props.insert(f.name.to_string(), s);
                continue;
            }
            props.insert(f.name.to_string(), self.shape(&f.shape));
            if f.required {
                required.push(f.name);
            }
        }
        json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
    }

    /// serde's default enum form: a unit variant is its name, any other is `{"Name": content}`.
    fn enumeration(&self, vs: &[trace::Variant]) -> Value {
        let mut one_of = Vec::new();
        // A variant no walk reached may be either form, with open content.
        let units: Vec<&str> = vs.iter().filter(|v| (v.unit && v.content == Shape::Unknown) || !v.seen).map(|v| v.name).collect();
        if !units.is_empty() {
            one_of.push(json!({"enum": units}));
        }
        for v in vs.iter().filter(|v| !(v.unit && v.content == Shape::Unknown)) {
            one_of.push(json!({"type": "object", "properties": {v.name: self.shape(&v.content)}, "required": [v.name], "additionalProperties": false}));
        }
        json!({"oneOf": one_of})
    }
}

enum KeyKind {
    Int,
    Names(Vec<&'static str>),
    Text,
}

fn int(k: Int) -> Value {
    match k.bounds() {
        Some((lo, hi)) => json!({"type": "integer", "minimum": json_int(lo), "maximum": json_int(hi)}),
        None => json!({"type": "integer"}),
    }
}

fn json_int(n: i128) -> Value {
    match (i64::try_from(n), u64::try_from(n)) {
        (Ok(i), _) => json!(i),
        (_, Ok(u)) => json!(u),
        _ => json!(n as f64),
    }
}

#[cfg(test)]
#[path = "hyprcut_schema_tests.rs"]
mod tests;
