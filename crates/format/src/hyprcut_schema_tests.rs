// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the film schema and `validate`, with a small JSON Schema checker of our own for the
//! keywords the generator writes (no checker crate is in the workspace).

use super::*;
use std::path::PathBuf;

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "fcproj" || x == "tokigami"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no film fixtures in {}", dir.display());
    out
}

fn upgraded_doc(bytes: &[u8]) -> Value {
    let mut r = Report::default();
    upgraded(bytes, &mut r).unwrap()
}

/// The schema, made once per test binary.
fn schema() -> &'static Value {
    static SCHEMA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    SCHEMA.get_or_init(|| film_schema().unwrap().0)
}

/// Checks `v` against the subset of JSON Schema 2020-12 that [`film_schema`] writes.
struct Checker<'s> {
    root: &'s Value,
}

impl Checker<'_> {
    fn errors(&self, v: &Value) -> Vec<String> {
        let mut out = Vec::new();
        self.check(self.root, v, "", &mut out);
        out
    }

    fn check(&self, s: &Value, v: &Value, path: &str, out: &mut Vec<String>) {
        if let Some(r) = s.get("$ref").and_then(Value::as_str) {
            let name = r.trim_start_matches("#/$defs/").replace("~1", "/").replace("~0", "~");
            match self.root["$defs"].get(&name) {
                Some(def) => self.check(def, v, path, out),
                None => out.push(format!("{path}: no definition {r}")),
            }
        }
        if let Some(c) = s.get("const")
            && c != v
        {
            out.push(format!("{path}: expected {c}"));
        }
        if let Some(e) = s.get("enum").and_then(Value::as_array)
            && !e.contains(v)
        {
            out.push(format!("{path}: {v} is not one of {e:?}"));
        }
        if let Some(t) = s.get("type")
            && !type_ok(t, v)
        {
            out.push(format!("{path}: a {} is not {t}", kind_of(v)));
            return;
        }
        self.alternatives(s, v, path, out);
        self.number(s, v, path, out);
        self.object(s, v, path, out);
        self.array(s, v, path, out);
    }

    fn alternatives(&self, s: &Value, v: &Value, path: &str, out: &mut Vec<String>) {
        for (key, exactly_one) in [("anyOf", false), ("oneOf", true)] {
            let Some(list) = s.get(key).and_then(Value::as_array) else { continue };
            let results: Vec<Vec<String>> = list.iter().map(|alt| self.sub(alt, v, path)).collect();
            let n = results.iter().filter(|r| r.is_empty()).count();
            if n == 0 {
                // the closest alternative says what is wrong
                // the closest alternative says what is wrong: fewest errors, the deepest first
                let depth = |r: &Vec<String>| r.iter().map(|e| e.split(": ").next().unwrap_or("").matches('/').count()).max().unwrap_or(0);
                out.extend(results.into_iter().min_by_key(|r| (r.len(), std::cmp::Reverse(depth(r)))).unwrap_or_default());
            } else if exactly_one && n > 1 {
                out.push(format!("{path}: matches {n} of oneOf"));
            }
        }
    }

    fn sub(&self, s: &Value, v: &Value, path: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.check(s, v, path, &mut out);
        out
    }

    fn number(&self, s: &Value, v: &Value, path: &str, out: &mut Vec<String>) {
        let Some(n) = v.as_f64() else { return };
        if s.get("minimum").and_then(Value::as_f64).is_some_and(|lo| n < lo) || s.get("maximum").and_then(Value::as_f64).is_some_and(|hi| n > hi) {
            out.push(format!("{path}: {v} out of range"));
        }
    }

    fn object(&self, s: &Value, v: &Value, path: &str, out: &mut Vec<String>) {
        let Some(o) = v.as_object() else { return };
        let props = s.get("properties").and_then(Value::as_object);
        for r in s.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if !o.contains_key(r) {
                out.push(format!("{path}: missing `{r}`"));
            }
        }
        for (k, item) in o {
            let p = format!("{path}/{k}");
            if let Some(names) = s.get("propertyNames") {
                key_ok(names, k).unwrap_or_else(|e| out.push(format!("{p}: {e}")));
            }
            match (props.and_then(|ps| ps.get(k)), s.get("additionalProperties")) {
                (Some(ps), _) => self.check(ps, item, &p, out),
                (None, Some(Value::Bool(false))) => out.push(format!("{p}: not allowed here")),
                (None, Some(extra)) if extra.is_object() => self.check(extra, item, &p, out),
                _ => {}
            }
        }
    }

    fn array(&self, s: &Value, v: &Value, path: &str, out: &mut Vec<String>) {
        let Some(a) = v.as_array() else { return };
        let prefix = s.get("prefixItems").and_then(Value::as_array);
        for (i, item) in a.iter().enumerate() {
            let p = format!("{path}/{i}");
            match (prefix.and_then(|ps| ps.get(i)), s.get("items")) {
                (Some(ps), _) => self.check(ps, item, &p, out),
                (None, Some(items)) => self.check(items, item, &p, out),
                _ => {}
            }
        }
        let len = a.len() as u64;
        if s.get("minItems").and_then(Value::as_u64).is_some_and(|n| len < n) || s.get("maxItems").and_then(Value::as_u64).is_some_and(|n| len > n) {
            out.push(format!("{path}: {len} items"));
        }
    }
}

fn type_ok(t: &Value, v: &Value) -> bool {
    match t {
        Value::Array(ts) => ts.iter().any(|t| type_ok(t, v)),
        Value::String(t) => match t.as_str() {
            "null" => v.is_null(),
            "boolean" => v.is_boolean(),
            "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
            "number" => v.is_number(),
            "string" => v.is_string(),
            "array" => v.is_array(),
            "object" => v.is_object(),
            _ => false,
        },
        _ => false,
    }
}

fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn key_ok(names: &Value, k: &str) -> Result<(), String> {
    if names.get("pattern").and_then(Value::as_str) == Some(INT_KEY_PATTERN) {
        let digits = k.strip_prefix('-').unwrap_or(k);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("key `{k}` is not a number"));
        }
    }
    if let Some(e) = names.get("enum").and_then(Value::as_array)
        && !e.iter().any(|n| n == k)
    {
        return Err(format!("key `{k}` is not one of {e:?}"));
    }
    Ok(())
}

#[test]
fn every_fixture_film_validates() {
    for (name, bytes) in fixtures() {
        let r = validate(&bytes);
        assert!(r.ok(), "{name}: {:?}", r.errors);
        assert!(!r.warnings.iter().any(|w| w.message.contains("could not follow")), "{name}: the checker and the reader disagree: {:?}", r.warnings);
        assert!(r.schema_version.is_some(), "{name}");
    }
}

#[test]
fn the_schema_accepts_every_fixture_film() {
    let checker = Checker { root: schema() };
    for (name, bytes) in fixtures() {
        let errs = checker.errors(&upgraded_doc(&bytes));
        assert!(errs.is_empty(), "{name}: {errs:#?}");
    }
}

/// A fixture in this build's schema with one value broken.
fn broken_film(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let (_, bytes) = fixtures().into_iter().find(|(n, _)| n == "v15-dng.fcproj").unwrap();
    let mut doc = upgraded_doc(&bytes);
    edit(&mut doc);
    serde_json::to_vec(&doc).unwrap()
}

#[test]
fn a_film_that_does_not_read_says_where_and_the_schema_agrees() {
    let bytes = broken_film(|d| d["project"]["items"]["1"]["kind"]["Media"]["info"]["video"]["width"] = json!("wide"));
    let r = validate(&bytes);
    assert!(!r.ok());
    let at = &r.errors[0].path;
    assert!(at.starts_with("/project/items/1/kind/Media/info/video"), "{:?}", r.errors);
    let errs = Checker { root: schema() }.errors(&serde_json::from_slice(&bytes).unwrap());
    assert!(errs.iter().any(|e| e.contains("/video/width")), "{errs:#?}");
}

#[test]
fn a_misspelt_key_opens_but_is_reported() {
    let bytes = broken_film(|d| d["project"]["items"]["1"]["nmae"] = json!("typo"));
    let r = validate(&bytes);
    assert!(r.ok(), "{:?}", r.errors);
    assert!(r.warnings.iter().any(|w| w.path == "/project/items/1/nmae"), "{:?}", r.warnings);
}

#[test]
fn not_a_film_is_one_error_for_the_whole_file() {
    for bytes in [&b"{\"format\": "[..], b"{\"format\": \"something.else\", \"schema_version\": 3}", b"[1, 2]"] {
        let r = validate(bytes);
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert_eq!(r.errors[0].path, "");
    }
}

#[test]
fn a_film_from_a_newer_build_is_refused_not_misread() {
    let bytes = broken_film(|d| d["schema_version"] = json!(crate::SCHEMA_VERSION + 1));
    let r = validate(&bytes);
    assert!(!r.ok());
    assert!(r.errors[0].message.to_lowercase().contains("newer") || r.errors[0].message.contains(&(crate::SCHEMA_VERSION + 1).to_string()), "{:?}", r.errors);
}

/// The fixtures hold media only; every other kind of project item reaches the schema by walking
/// the types.
#[test]
fn the_schema_describes_item_kinds_no_fixture_holds() {
    let defs = schema()["$defs"].as_object().unwrap();
    let kinds = defs.values().find(|d| d["title"] == "ItemKind").expect("ItemKind in the schema");
    let open: Vec<&Value> =
        kinds["oneOf"].as_array().unwrap().iter().filter(|alt| alt["properties"].as_object().is_some_and(|p| p.values().any(|c| c == &json!({})))).collect();
    assert!(open.is_empty(), "item kinds with unknown content: {open:?}");
    for kind in ["Sequence", "Graphic"] {
        assert!(kinds["oneOf"].as_array().unwrap().iter().any(|alt| alt["properties"].get(kind).is_some()), "{kind} missing");
    }
}

/// `required` is what the reader cannot do without: a film's name, not its notes (which have a
/// default).
#[test]
fn the_schema_requires_what_the_reader_needs_and_no_more() {
    let defs = schema()["$defs"].as_object().unwrap();
    let project = defs.values().find(|d| d["title"] == "Project").expect("Project in the schema");
    let required: Vec<&str> = project["required"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(required.contains(&"name") && required.contains(&"items"), "{required:?}");
    assert!(!required.contains(&"notes") && !required.contains(&"luts"), "{required:?}");
}
