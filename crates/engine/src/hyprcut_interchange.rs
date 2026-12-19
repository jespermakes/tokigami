//! Hyprcut: File > Import from Another Editor and File > Export for Another Editor (Jesper Makes
//! fork).
//!
//! - `hyprcut.interchange.import {path, bin?}` takes any file another editor wrote and picks the
//!   reader from the file: a Premiere Pro project, FCPXML (or a `.fcpxmld` bundle) from Final Cut
//!   Pro or DaVinci Resolve, Premiere Pro XML, a Kdenlive project, OpenTimelineIO, AAF, OMF or an
//!   EDL. Resolve's own `.drp`/`.drt` and Final Cut libraries are refused with what to export
//!   instead. The answer's `notCarried` lists what did not come across (AGENTS.md rule 15).
//! - `hyprcut.interchange.export {editor, path, sequence?}` writes the active (or named) sequence
//!   for an editor by name ([`Editor`]): Premiere Pro (FCP7 XML), DaVinci Resolve and Final Cut
//!   Pro (FCPXML 1.10; a path ending `.fcpxmld` writes a Final Cut bundle with 1.11), Avid (AAF,
//!   media linked where it is), Kdenlive and OTIO (OpenTimelineIO), EDL.
//! - `hyprcut.interchange.editors` lists the editors, for the export dialog and agents.
//!
//! Every format goes the way a Premiere project goes ([`crate::hyprcut_premiere`]): read, footage
//! found and opened ([`prepare_at`], on a worker in the app), then installed with no drive call,
//! one undo step (SP-06: EDL, AAF and OMF too; their embedded audio is written on the worker).
//! Called in place (CLI, headless agents) EDL, AAF and OMF keep upstream's import. An export run
//! by the app goes to [`export_worker`]: a session of its own on a worker writes the file.
//!
//! Hook: `commands.rs` adds [`commands`].

use std::path::Path;

use filmcraft_interchange::hyprcut_interchange::{self as ix, Editor, Source};
use filmcraft_interchange::{ExportOptions, Format, ImportOptions};
use filmcraft_project::{BinId, ItemId};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, has_seq, str_p};
use crate::hyprcut_premiere::{self as premiere, Prepared, Progress, ReadDoc};
use crate::{EngineError, MediaPool, Result, Services, Session};

/// The editor table, for the app (which does not depend on the interchange crate).
pub use filmcraft_interchange::hyprcut_interchange as table;

pub const IMPORT: &str = "hyprcut.interchange.import";
pub const EXPORT: &str = "hyprcut.interchange.export";
pub const EDITORS: &str = "hyprcut.interchange.editors";

/// Largest document read: an hour-long film's XML is tens of MiB.
const MAX_DOCUMENT: u64 = 512 * 1024 * 1024;

/// The file to read for `path`: a `.fcpxmld` bundle is a folder with `Info.fcpxml` inside.
pub fn document_file(path: &str) -> String {
    let p = Path::new(path);
    let bundle = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("fcpxmld"));
    if bundle && p.is_dir() { p.join("Info.fcpxml").to_string_lossy().into_owned() } else { path.to_string() }
}

/// How a file from another editor is brought in.
pub enum Plan {
    /// A Premiere Pro project: [`premiere::import`].
    Premiere,
    /// Read here, then found and installed as a Premiere project is.
    Read(Source),
    /// Upstream's `interchange::import` (EDL, AAF, OMF).
    Upstream(Format),
}

/// Decide how to read `path` (the bytes of [`document_file`]). Errors say what to do instead.
pub fn plan(path: &str, bytes: &[u8]) -> std::result::Result<Plan, String> {
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let source = ix::detect(&name, bytes).ok_or_else(|| ix::unknown(&name).to_string())?;
    if let Some(why) = ix::refusal(source) {
        return Err(why.to_string());
    }
    Ok(match source {
        Source::Format(Format::Prproj) => Plan::Premiere,
        Source::Format(f @ (Format::Edl | Format::Aaf | Format::Omf)) => Plan::Upstream(f),
        other => Plan::Read(other),
    })
}

/// Every drive job of an import that goes the Premiere way: read the document, parse it, find
/// and open its footage. Runs on a worker in the app.
pub fn prepare(services: &dyn Services, pool: &MediaPool, data_dir: Option<&Path>, path: &str, progress: &Progress) -> std::result::Result<Prepared, String> {
    prepare_at(services, pool, data_dir, path, None, progress)
}

/// [`prepare`], reading an EDL at `edl_rate` (an EDL names no frame rate: the app passes the one
/// asked for, else the open sequence's). AAF and OMF embedded audio is written next to the
/// document here, on the worker.
pub fn prepare_at(
    services: &dyn Services,
    pool: &MediaPool,
    data_dir: Option<&Path>,
    path: &str,
    edl_rate: Option<filmcraft_time::FrameRate>,
    progress: &Progress,
) -> std::result::Result<Prepared, String> {
    progress.stage(premiere::STAGE_READ, 0);
    let file = document_file(path);
    let bytes = services.read_file_bounded(&file, MAX_DOCUMENT).map_err(|e| format!("{path}: {e}"))?;
    let source = match plan(path, &bytes)? {
        Plan::Read(source) => source,
        Plan::Upstream(format) => Source::Format(format),
        Plan::Premiere => return Err(format!("{path}: not read this way")),
    };
    let document = std::path::absolute(path).unwrap_or_else(|_| Path::new(path).to_path_buf());
    let opts = ImportOptions {
        base_dir: Path::new(&std::path::absolute(&file).unwrap_or_else(|_| file.clone().into())).parent().map(|d| d.to_string_lossy().into_owned()),
        name: document.file_stem().map(|n| n.to_string_lossy().into_owned()),
        edl_frame_rate: edl_rate,
    };
    let (fragment, report, format) = match source {
        Source::Format(format @ (Format::Aaf | Format::Omf)) => {
            let r = if format == Format::Aaf { filmcraft_interchange::aaf::import(&bytes, &opts) } else { filmcraft_interchange::omf::import(&bytes, &opts) };
            let (mut fragment, extracted, report) = r.map_err(|e| format!("{path}: {e}"))?;
            for m in extracted {
                let written = write_embedded(services, &m.path, &m.wav)?;
                if written != m.path
                    && let Some(media) = fragment.project.item_mut(m.item).and_then(|i| i.as_media_mut())
                {
                    media.media = filmcraft_project::MediaRef::File { path: written };
                }
            }
            (fragment, report, format.name())
        }
        Source::Kdenlive => {
            let (f, r) = ix::import_kdenlive(&bytes, &opts).map_err(|e| format!("{path}: {e}"))?;
            (f, r, filmcraft_interchange::hyprcut_kdenlive::NAME)
        }
        Source::Format(format) => {
            let (f, r) = filmcraft_interchange::import_with(&bytes, format, &opts).map_err(|e| format!("{path}: {e}"))?;
            (f, r, format.name())
        }
        _ => return Err(format!("{path}: not read this way")),
    };
    for item in fragment.project.items.values() {
        if let Some(q) = item.as_sequence() {
            q.settings.validate().map_err(|e| format!("{path}: invalid imported sequence settings: {e}"))?;
        }
    }
    let read = ReadDoc {
        format,
        not_carried: ix::not_carried(&report),
        report: report.entries.iter().map(|e| if e.count > 1 { format!("{} ({} times)", e.message, e.count) } else { e.message.clone() }).collect(),
        fragment,
        fitted: (0, 0, 0),
    };
    premiere::prepare_read(services, pool, data_dir, path, read, progress)
}

/// An AAF's or OMF's embedded audio, written as a new file at `path`, or `name (2).wav` and on
/// when that is taken: never over a file that is there. The path written.
fn write_embedded(services: &dyn Services, path: &str, wav: &[u8]) -> std::result::Result<String, String> {
    let (folder, name) = path.split_at(path.rfind(['/', '\\']).map_or(0, |i| i + 1));
    if matches!(name, "" | "." | "..") {
        return Err(format!("{path}: missing audio file name"));
    }
    let (stem, extension) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    for number in 1..=1_000 {
        let candidate = if number == 1 { path.to_owned() } else { format!("{folder}{stem} ({number}){extension}") };
        match services.write_file_new(&candidate, wav) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{candidate}: {e}")),
        }
    }
    Err(format!("{path}: no unused embedded-audio filename after 1000 attempts"))
}

/// `hyprcut.interchange.export` with `p`, ready to run on a worker (SP-06): a session of its own
/// with the film as it is now (shared, not copied) writes the file, so the window never waits on
/// the drive. What it writes is what the command writes in place.
pub fn export_worker(s: &Session, p: &Value) -> impl FnOnce() -> Result<Value> + Send + 'static {
    let (project, state, prefs, path) = (s.project.clone(), s.state.clone(), s.prefs.clone(), s.path.clone());
    let (media, services) = (s.media.clone(), s.services.clone());
    let p = p.clone();
    move || {
        let mut w = Session::new(services);
        w.project = project;
        w.state = state;
        w.prefs = prefs;
        w.path = path;
        w.media = media;
        export(&mut w, &p)
    }
}

/// `hyprcut.interchange.import`: with a worker's import staged it only installs; otherwise (CLI,
/// control channel, agents) it reads in place first.
pub fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let path = str_p(p, "path").ok_or_else(|| bad(IMPORT, "need `path`"))?.to_string();
    let bin = p.get("bin").and_then(Value::as_u64).map(BinId);
    if let Some(prepared) = premiere::take_import(&path) {
        return premiere::install(s, prepared, bin, false);
    }
    // Resolve's own files and Final Cut libraries are answered by name, before any read
    let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(why) = ix::detect(&name, b"").and_then(ix::refusal) {
        return Err(EngineError::Other(why.to_string()));
    }
    let file = document_file(&path);
    let bytes = s.services.read_file_bounded(&file, MAX_DOCUMENT).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    match plan(&path, &bytes).map_err(EngineError::Other)? {
        Plan::Premiere => premiere::import(s, &path, bin, false),
        Plan::Upstream(format) => {
            // an EDL names no frame rate: the one asked for, else the open sequence's
            let rate = p.get("fps").and_then(Value::as_f64).filter(|r| r.is_finite() && *r > 0.0).map(filmcraft_time::FrameRate::from_f64);
            let rate = rate.or_else(|| s.active_sequence().map(|q| q.settings.frame_rate));
            let mut out = crate::interchange::import_at(s, &path, &bytes, format, bin, rate)?;
            out["notCarried"] = out["report"].clone();
            Ok(out)
        }
        Plan::Read(_) => {
            let prepared =
                prepare(&*s.services.clone(), &s.media.clone(), premiere::data_dir(s).as_deref(), &path, &Progress::default()).map_err(EngineError::Other)?;
            premiere::install(s, prepared, bin, false)
        }
    }
}

/// `hyprcut.interchange.export`.
pub fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let editor = str_p(p, "editor").and_then(Editor::from_id).ok_or_else(|| {
        let ids: Vec<&str> = Editor::ALL.iter().map(|e| e.id()).collect();
        bad(EXPORT, format!("need `editor`: one of {}", ids.join(", ")))
    })?;
    let path = str_p(p, "path").ok_or_else(|| bad(EXPORT, "need `path`"))?.to_string();
    let seq = p.get("sequence").and_then(Value::as_u64).map(ItemId).or(s.state.active_sequence).ok_or(EngineError::NoSequence)?;
    if s.project.sequence(seq).is_none() {
        return Err(EngineError::NoSequence);
    }
    let mut out = if editor == Editor::Avid { export_avid(s, &path, seq)? } else { export_text(s, editor, &path, seq)? };
    out["editor"] = json!(editor.name());
    out["format"] = json!(editor.format().name());
    out["howToOpen"] = json!(editor.how_to_open());
    Ok(out)
}

fn export_text(s: &mut Session, editor: Editor, path: &str, seq: ItemId) -> Result<Value> {
    let bundle = editor == Editor::FinalCutPro && path.to_ascii_lowercase().ends_with(".fcpxmld");
    let written = if bundle { format!("{}/Info.fcpxml", path.trim_end_matches('/')) } else { path.to_string() };
    let opts = ExportOptions {
        relative_to: Path::new(&written).parent().map(|d| d.to_string_lossy().into_owned()),
        name: s.project.item(seq).map(|i| i.name.clone()),
        ..Default::default()
    };
    // Other apps open the paths the document writes: resolved files, not stored paths.
    let resolved = crate::doc_path::resolved_project(&s.project, |p| s.media.follow(p));
    let (bytes, report) = ix::export_for(&resolved, seq, editor, bundle, &opts).map_err(|e| EngineError::Other(e.to_string()))?;
    if bundle && !s.services.export_in_memory() {
        std::fs::create_dir_all(path).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    }
    s.services.write_file(&written, &bytes).map_err(|e| EngineError::Other(format!("{written}: {e}")))?;
    let lines: Vec<String> = report.entries.iter().map(|e| e.message.clone()).collect();
    Ok(json!({"path": path, "bytes": bytes.len(), "notCarried": ix::not_carried(&report), "report": lines}))
}

/// Avid: AAF with the media linked where it is. A clip that plays a container's second audio
/// stream can't be linked, so then the sound is embedded in the AAF, and the answer says so.
fn export_avid(s: &mut Session, path: &str, seq: ItemId) -> Result<Value> {
    let linked = crate::aaf_omf::export_aaf(s, &json!({"path": path, "sequence": seq.0, "audio": "linked"}));
    let (mut out, embedded) = match linked {
        Ok(v) => (v, false),
        Err(e) if e.to_string().contains("audio stream") => {
            (crate::aaf_omf::export_aaf(s, &json!({"path": path, "sequence": seq.0, "audio": "embedded"}))?, true)
        }
        Err(e) => return Err(e),
    };
    let mut lost: Vec<Value> = out["report"].as_array().cloned().unwrap_or_default();
    if embedded {
        lost.push(json!("Some clips play a second sound stream of their file, which an AAF can't link to: the sound is embedded in the AAF instead."));
    }
    out["notCarried"] = Value::Array(lost);
    Ok(out)
}

/// `hyprcut.interchange.editors`: the editors a film can be written for.
fn editors(_: &mut Session, _: &Value) -> Result<Value> {
    let list: Vec<Value> = Editor::ALL
        .iter()
        .map(|e| json!({"id": e.id(), "name": e.name(), "format": e.format().name(), "extension": e.extension(), "howToOpen": e.how_to_open()}))
        .collect();
    Ok(json!({"editors": list, "reads": ix::EXTENSIONS}))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let named = crate::commands::NamedKeys::NONE;
    let mut out = crate::hyprcut_bg_job::commands(); // the answers of the app's worker jobs
    out.extend(vec![
        CommandSpec {
            id: IMPORT,
            label: "Import from Another Editor…",
            menu: &["File"],
            shortcut: None,
            params: r#"{"path":str,"bin":binId?,"fps":num?}"#,
            enabled: always,
            run: import,
            journal: true,
            named,
        },
        CommandSpec {
            id: EXPORT,
            label: "Export for Another Editor…",
            menu: &["File"],
            shortcut: None,
            params: r#"{"editor":"premiere|resolve|finalcut|avid|kdenlive|otio|edl","path":str,"sequence":id?}"#,
            enabled: has_seq,
            run: export,
            journal: true,
            named,
        },
        CommandSpec {
            id: EDITORS,
            label: "Editors to Export For",
            menu: &[],
            shortcut: None,
            params: "{}",
            enabled: always,
            run: editors,
            journal: false,
            named,
        },
    ]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hyprcut-ix-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// SP-06: an EDL is read, found and opened on the worker, then installed from what the
    /// worker staged, as a Premiere project is: the install reads nothing.
    #[test]
    fn an_edl_is_prepared_on_the_worker_and_installed_from_it() {
        let dir = tmp("edl");
        let edl = dir.join("cut.edl");
        std::fs::write(
            &edl,
            "TITLE: Cut\nFCM: NON-DROP FRAME\n\n001  AX       V     C        00:00:00:00 00:00:01:00 01:00:00:00 01:00:01:00\n* FROM CLIP NAME: shot.mov\n",
        )
        .unwrap();
        let path = edl.to_string_lossy().into_owned();
        let mut s = Session::default();
        let rate = Some(filmcraft_time::FrameRate::from_f64(25.0));
        let prepared = prepare_at(&*s.services.clone(), &s.media.clone(), None, &path, rate, &Progress::default()).expect("an EDL is read on the worker");
        let before = s.project.items.values().filter(|i| i.as_sequence().is_some()).count();
        let r = premiere::replay_import(prepared, || s.execute(IMPORT, json!({"path": path}))).unwrap();
        let after = s.project.items.values().filter(|i| i.as_sequence().is_some()).count();
        assert!(after > before, "the EDL's sequence is in the film: {r}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// SP-06: the export run on a worker writes what the command writes in place.
    #[test]
    fn the_worker_export_writes_what_the_command_writes() {
        let dir = tmp("export");
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let here = dir.join("here.otio").to_string_lossy().into_owned();
        let there = dir.join("there.otio").to_string_lossy().into_owned();
        s.execute(EXPORT, json!({"editor": "otio", "path": here})).unwrap();
        let job = export_worker(&s, &json!({"editor": "otio", "path": there}));
        let r = std::thread::spawn(job).join().unwrap().unwrap();
        assert_eq!(r["path"], json!(there));
        let a = std::fs::read_to_string(&here).unwrap();
        let b = std::fs::read_to_string(&there).unwrap();
        assert_eq!(a.len(), b.len(), "the same document, written off the window's thread");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
