//! Hyprcut: a film in from another editor, and out for one (Jesper Makes fork).
//!
//! One table of the editors people leave and the files that carry a cut between them and
//! Tokigami ([`Editor`]), the sniffing that picks a reader for any file another editor wrote
//! ([`detect`]), the Kdenlive reader's FilmCraft side ([`import_kdenlive`]) and the export per
//! editor ([`export_for`]). No file I/O (layer L2): the engine reads and writes.
//!
//! craft-libs candidate (AGENTS.md rule 9): [`Editor`] and the bundle naming are policy and stay
//! in the app; the readers and writers they call live in craft-timeline and craft-aaf already,
//! except the Kdenlive reader ([`crate::hyprcut_kdenlive`]).

use filmcraft_project::{ItemKind, Project};

use crate::{Error, ExportOptions, FcpxmlVersion, Format, ImportOptions, Imported, Level, Report, Result};

/// The editors a cut goes to, by the name their users know them by, and the file that carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Editor {
    PremierePro,
    DavinciResolve,
    FinalCutPro,
    Avid,
    Kdenlive,
    Otio,
    Edl,
}

impl Editor {
    pub const ALL: [Editor; 7] = [Editor::PremierePro, Editor::DavinciResolve, Editor::FinalCutPro, Editor::Avid, Editor::Kdenlive, Editor::Otio, Editor::Edl];

    /// The id commands take (`hc run hyprcut.interchange.export '{"editor":"resolve",...}'`).
    pub fn id(self) -> &'static str {
        match self {
            Editor::PremierePro => "premiere",
            Editor::DavinciResolve => "resolve",
            Editor::FinalCutPro => "finalcut",
            Editor::Avid => "avid",
            Editor::Kdenlive => "kdenlive",
            Editor::Otio => "otio",
            Editor::Edl => "edl",
        }
    }

    /// The editor or format by name, as the menu shows it.
    pub fn name(self) -> &'static str {
        match self {
            Editor::PremierePro => "Premiere Pro",
            Editor::DavinciResolve => "DaVinci Resolve",
            Editor::FinalCutPro => "Final Cut Pro",
            Editor::Avid => "Avid Media Composer",
            Editor::Kdenlive => "Kdenlive",
            Editor::Otio => "OpenTimelineIO",
            Editor::Edl => "EDL (CMX 3600)",
        }
    }

    pub fn from_id(id: &str) -> Option<Editor> {
        let id = id.trim().to_ascii_lowercase();
        Editor::ALL.into_iter().find(|e| e.id() == id || e.name().to_ascii_lowercase() == id)
    }

    /// The format written for this editor.
    pub fn format(self) -> Format {
        match self {
            Editor::PremierePro => Format::Fcp7Xml,
            Editor::DavinciResolve | Editor::FinalCutPro => Format::Fcpxml,
            Editor::Avid => Format::Aaf,
            Editor::Kdenlive | Editor::Otio => Format::Otio,
            Editor::Edl => Format::Edl,
        }
    }

    /// File extension of what is written (without the dot).
    pub fn extension(self) -> &'static str {
        self.format().extension()
    }

    /// FCPXML version: 1.10 opens in DaVinci Resolve 18 and later and in Final Cut Pro 10.6 and
    /// later. A `.fcpxmld` bundle for Final Cut Pro carries 1.11.
    pub fn fcpxml_version(self, bundle: bool) -> FcpxmlVersion {
        if bundle { FcpxmlVersion::V1_11 } else { FcpxmlVersion::V1_10 }
    }

    /// How the person opens the file in that editor: one line shown after the export.
    pub fn how_to_open(self) -> &'static str {
        match self {
            Editor::PremierePro => "In Premiere Pro: File > Import, pick the .xml file.",
            Editor::DavinciResolve => "In DaVinci Resolve: File > Import > Timeline, pick the .fcpxml file.",
            Editor::FinalCutPro => "In Final Cut Pro: File > Import > XML, pick the .fcpxml file.",
            Editor::Avid => "In Media Composer: File > Import, pick the .aaf file; the media is linked where it is.",
            Editor::Kdenlive => "In Kdenlive: its OpenTimelineIO import, pick the .otio file.",
            Editor::Otio => "Any editor or tool that reads OpenTimelineIO opens the .otio file.",
            Editor::Edl => "Any editor opens a CMX 3600 EDL: one video track, up to four audio channels.",
        }
    }
}

/// What a file from another editor is, by its bytes and its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A format the interchange crate reads.
    Format(Format),
    /// A Kdenlive project.
    Kdenlive,
    /// A DaVinci Resolve project or timeline file: Resolve's own format, which no other editor
    /// reads. The person exports FCPXML or AAF from Resolve instead.
    ResolveOwn,
    /// Final Cut Pro's own library (`.fcpbundle`): export FCPXML from Final Cut instead.
    FinalCutLibrary,
}

/// File extensions [`detect`] knows (lower case), for the file picker.
pub const EXTENSIONS: [&str; 12] = ["prproj", "xml", "fcpxml", "fcpxmld", "otio", "edl", "aaf", "omf", "kdenlive", "drp", "drt", "fcpbundle"];

/// Pick the reader for a file another editor wrote. `bytes` is the file (for a `.fcpxmld`
/// bundle, its `Info.fcpxml`).
pub fn detect(name: &str, bytes: &[u8]) -> Option<Source> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "drp" | "drt" => return Some(Source::ResolveOwn),
        "fcpbundle" => return Some(Source::FinalCutLibrary),
        "kdenlive" => return Some(Source::Kdenlive),
        _ => {}
    }
    if crate::hyprcut_kdenlive::sniff(bytes) {
        return Some(Source::Kdenlive);
    }
    let hint = (!ext.is_empty()).then_some(ext.as_str());
    crate::detect(bytes, hint).map(Source::Format)
}

/// What to tell the person about a file Tokigami does not read.
pub fn refusal(source: Source) -> Option<&'static str> {
    match source {
        Source::ResolveOwn => Some(
            "This is DaVinci Resolve's own project or timeline file, which only Resolve reads. In Resolve, use File > Export > Timeline and pick FCPXML (or AAF), then import that file here.",
        ),
        Source::FinalCutLibrary => Some("This is a Final Cut Pro library. In Final Cut Pro, use File > Export XML, then import the .fcpxml file here."),
        _ => None,
    }
}

/// Read a Kdenlive project into a project fragment, as [`crate::import_with`] does for the other
/// formats.
pub fn import_kdenlive(bytes: &[u8], opts: &ImportOptions) -> Result<(Imported, Report)> {
    let text = crate::decode_text(bytes);
    let mut report = Report::default();
    let shared = crate::hyprcut_kdenlive::read(&text, opts.base_dir.as_deref(), opts.name.as_deref(), &mut report)?;
    let mut imported = crate::timeline_model::into_film(shared, &mut report)?;
    fill_transition_params(&mut imported.project);
    crate::finish_import(&mut imported, &mut report)?;
    Ok((imported, report))
}

/// The Kdenlive reader names its dissolves without parameters; give them the effect's defaults.
fn fill_transition_params(project: &mut Project) {
    for item in project.items.values_mut() {
        let ItemKind::Sequence(seq) = &mut item.kind else { continue };
        let seq = std::sync::Arc::make_mut(seq);
        for track in seq.video_tracks.iter_mut().chain(seq.audio_tracks.iter_mut()) {
            for t in &mut track.transitions {
                if t.effect.params.is_empty()
                    && let Some(def) = filmcraft_project::find_effect(&t.effect.effect)
                {
                    t.effect = def.instance();
                }
            }
        }
    }
}

/// Export `sequence` for `editor`. `bundle` writes FCPXML 1.11 for a `.fcpxmld` bundle (the
/// engine puts it in the bundle as `Info.fcpxml`). Media is referenced where it is (AAF linked).
pub fn export_for(project: &Project, sequence: filmcraft_project::ItemId, editor: Editor, bundle: bool, opts: &ExportOptions) -> Result<(Vec<u8>, Report)> {
    let mut opts = opts.clone();
    opts.fcpxml_version = editor.fcpxml_version(bundle && editor == Editor::FinalCutPro);
    if editor == Editor::PremierePro {
        opts.xmeml_version = 5;
    }
    let (bytes, mut report) = crate::export(project, sequence, editor.format(), &opts)?;
    if editor == Editor::Kdenlive {
        report.info("Kdenlive gets an OpenTimelineIO file: Tokigami does not write .kdenlive projects yet.");
    }
    Ok((bytes, report))
}

/// The lines a person reads after an import or export: what did not come across, or came
/// across changed. Warnings first, then the assumptions a reader or writer made (an exporter
/// reports a whole track left out of an EDL at info level, so every line is shown).
pub fn not_carried(report: &Report) -> Vec<String> {
    let line = |e: &crate::ReportEntry| if e.count > 1 { format!("{} ({} times)", e.message, e.count) } else { e.message.clone() };
    let warnings = report.entries.iter().filter(|e| e.level == Level::Warning).map(line);
    warnings.chain(report.entries.iter().filter(|e| e.level != Level::Warning).map(line)).collect()
}

/// Why a transition another editor named does not come across, or None when Tokigami has it.
/// `craft-prproj` asks the shared table with a report it then drops, so a Premiere project's
/// unknown transitions became Cross Dissolves with nothing said: the Premiere import asks here.
pub fn unsupported_transition(name: &str, audio: bool) -> Option<String> {
    let mut report = craft_timeline::Report::default();
    craft_timeline::build::transition_effect(&crate::timeline_model::FilmCatalog, name, audio, &mut report);
    report.entries.into_iter().next().map(|e| e.message)
}

/// A path for `editor`'s file: `stem` with the right extension (`.fcpxmld` for a bundle).
pub fn file_name(stem: &str, editor: Editor, bundle: bool) -> String {
    let stem = stem.replace(['/', '\\', ':'], "_");
    let stem = if stem.trim().is_empty() { "Sequence".to_string() } else { stem };
    if bundle && editor == Editor::FinalCutPro { format!("{stem}.fcpxmld") } else { format!("{stem}.{}", editor.extension()) }
}

/// An error for a file another editor wrote that is not a timeline Tokigami reads.
pub fn unknown(name: &str) -> Error {
    Error::Other(format!(
        "{name}: not a file Tokigami reads from another editor. It reads Premiere Pro projects (.prproj), Final Cut Pro and DaVinci Resolve FCPXML (.fcpxml, .fcpxmld), Premiere Pro XML (.xml), Kdenlive projects (.kdenlive), AAF, OMF, OpenTimelineIO and EDL."
    ))
}
