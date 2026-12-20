//! File ▸ New ▸ Project…: a name and a folder for a project that starts saved.

use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamResult};
use craft::ui::runtime::requests::PathKind;
use filmcraft_engine::{EngineError, Services};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::panels::command_forms::{self, Accepted, ActionDone, FormOwner};
use crate::panels::save_prompts;
use crate::state::Mode;

/// The project the form asked for. A save prompt holds it while the open project's changes are decided.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Request {
    name: String,
    /// The folder the project's file goes into; `None` starts it unsaved.
    folder: Option<String>,
    /// Hyprcut fork (film folder): a script to bring into the new film's folder.
    script: Option<String>,
    /// How creating it went.
    outcome: OnceLock<Result<(), String>>,
}

impl Request {
    #[cfg(test)]
    pub(crate) fn unsaved(name: &str) -> Self {
        Self { name: name.into(), folder: None, script: None, outcome: OnceLock::new() }
    }

    fn path(&self) -> Option<String> {
        if crate::hyprcut_box::on() {
            return self.folder.as_ref().map(|place| crate::hyprcut_box::film_path(place, &self.name)); // Hyprcut fork: the film folder
        }
        self.folder.as_ref().map(|folder| Path::new(folder).join(file_name(&self.name)).to_string_lossy().into_owned())
    }

    /// Creates the project in place of the open one. `discard`: the user chose to drop the open one's changes.
    pub(crate) fn create(&self, app: &mut FilmcraftApp, discard: bool) -> Result<Value, EngineError> {
        let mut params = json!({"name": self.name, "force": discard});
        if let Some(path) = self.path() {
            params["path"] = json!(path);
            crate::hyprcut_box::new_params(&mut params, self.script.as_deref()); // Hyprcut fork: the film folder
        }
        app.session.execute("file.newProject", params)
    }

    /// The project was created, or could not be.
    pub(crate) fn finish(&self, app: &mut FilmcraftApp, created: Result<(), String>) {
        if created.is_ok() {
            // From Home, the editor shows the project.
            if app.ui.mode == Mode::Home {
                app.ui.mode = Mode::Edit;
            }
            if let Some(path) = self.path() {
                crate::menus::saved_status(app, "file.saveAs", &path);
            }
            if let Some(folder) = &self.folder
                && app.session.prefs.general.new_project_folder != *folder
            {
                let mut next = app.session.prefs.clone();
                next.general.new_project_folder.clone_from(folder);
                if let Err(e) = app.session.set_prefs(next) {
                    app.ui.status = e.to_string();
                }
            }
        }
        let _ = self.outcome.set(created);
    }
}

fn file_name(project: &str) -> String {
    crate::hyprcut_format::file_name(project) // Hyprcut fork: `.tokigami` with the skin on
}

/// The project's name as typed, without the spaces around it or a `.fcproj` or `.tokigami` at its end.
fn clean(name: &str) -> &str {
    filmcraft_engine::hyprcut_format::split(name.trim()).0.trim() // Hyprcut fork: `.tokigami` too
}

/// The names in `folder`, in lower case: case makes no difference on most systems.
fn names_in(services: &dyn Services, folder: &str) -> Vec<String> {
    services.list_dir(folder).and_then(Result::ok).unwrap_or_default().iter().map(|name| name.to_lowercase()).collect()
}

/// "Untitled", or the first "Untitled 2", "Untitled 3", … that `folder` has no project of.
fn suggestion(services: &dyn Services, folder: &str) -> String {
    let base = tl!("Untitled");
    let taken = if folder.is_empty() { Vec::new() } else { names_in(services, folder) };
    let mut name = base.to_string();
    let mut n = 1;
    while taken.contains(&crate::hyprcut_box::taken_key(file_name(&name), &name)) {
        n += 1;
        name = format!("{base} {n}");
    }
    name
}

fn is_folder(services: &dyn Services, folder: &str) -> bool {
    !folder.is_empty() && !matches!(services.list_dir(folder), Some(Err(_)))
}

/// The folder the last project went into, or Documents, or the home folder.
fn start_folder(app: &FilmcraftApp) -> String {
    let services = &*app.session.services;
    let last = app.session.prefs.general.new_project_folder.clone();
    if let Some(place) = crate::hyprcut_box::start_place(services, &last) {
        return place; // Hyprcut fork: Videos/Tokigami
    }
    [Some(last), services.documents_dir(), services.home_dir()].into_iter().flatten().find(|folder| is_folder(services, folder)).unwrap_or_default()
}

/// Why the project can't be created, for what the form can tell without trying.
fn refusal(services: &dyn Services, request: &Request) -> Option<String> {
    const RESERVED: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    if request.name.is_empty() {
        return Some(tl!("Enter a project name").to_string());
    }
    if request.name.contains(|c: char| RESERVED.contains(&c) || c.is_control()) {
        return Some(tlf!("A project name can't contain {characters}", characters = "/ \\ : * ? \" < > |"));
    }
    let folder = request.folder.as_ref()?;
    if let Some(r) = crate::hyprcut_box::refusal(services, folder, &request.name) {
        return r; // Hyprcut fork: the place is made; a folder of the film's name is taken
    }
    if !Path::new(folder).is_absolute()
        || matches!(services.list_dir(folder), Some(Err(e)) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory))
    {
        return Some(tl!("There is no folder at this location").to_string());
    }
    let taken = request.path().is_some_and(|path| services.file_size(&path).is_ok());
    taken.then(|| tlf!("“{name}” already exists in this folder", name = file_name(&request.name)))
}

/// Opens the New Project form.
pub(crate) fn open(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let host = craft::host::Host::try_of_ctx(ctx);
    let files = host.as_ref().map(|host| host.files());
    // A browser has no folder to choose: its form asks only for a name.
    let folders = !files.is_some_and(|files| files.browser_saves());
    let can_browse = files.is_some_and(|files| files.can_pick());
    let folder = if folders { start_folder(app) } else { String::new() };
    let suggested = suggestion(&*app.session.services, &folder);
    let owner = NewProject { folders, suggested: suggested.clone(), location: folder.clone(), asked: None };
    let form = HostedParamDialog::new(ctx, "newProject", DialogFields::new(), move |fields| {
        let mut rows = vec![Param::new("name", tl!("Project Name"), ParamKind::text(suggested.clone())).select_on_focus()];
        if folders {
            rows.push(Param::new("location", tl!("Location"), ParamKind::text(folder.clone())).browse(PathKind::Folder).browse_enabled(can_browse));
        }
        if crate::hyprcut_box::on() {
            rows = crate::hyprcut_box::rows(&suggested, &folder, folders, can_browse); // Hyprcut fork: New Film
        }
        ParamDialog::new("newProject", crate::hyprcut_box::title(), rows)
            .ok_label(tl!("Create").into())
            .ok_key("create")
            .opens_on_field(true)
            .shaped(command_forms::width(command_forms::MENU_DIALOG))
            .values(Bind::bound(fields))
    });
    command_forms::open(app, ctx, form, Box::new(owner))
}

struct NewProject {
    /// Whether the form asks for a folder.
    folders: bool,
    /// The name the form suggested for `location`.
    suggested: String,
    location: String,
    /// The project waiting for the save prompt's answer.
    asked: Option<Arc<Request>>,
}

impl FormOwner for NewProject {
    fn each_pass(&mut self, app: &mut FilmcraftApp, _: &egui::Context, form: &mut HostedParamDialog) -> ActionDone {
        // A name left as suggested follows the folder.
        if let Some(location) = form.fields().text("location").filter(|location| *location != self.location) {
            self.location = location.to_owned();
            let folder = filmcraft_engine::export_tools::expand_home(self.location.trim());
            let suggested = suggestion(&*app.session.services, &folder);
            if form.fields().text("name") == Some(self.suggested.as_str()) && suggested != self.suggested {
                form.set_field("name", suggested.clone().into());
                self.suggested = suggested;
            }
        }
        if let Some(request) = &self.asked {
            match request.outcome.get() {
                Some(created) => {
                    form.answer_ok(created.clone().map_err(Into::into));
                    self.asked = None;
                }
                // The prompt closed without an answer to go on with.
                None if !save_prompts::waiting_to_create(app, request) => {
                    form.withdraw_ok();
                    self.asked = None;
                }
                None => {}
            }
        }
        ActionDone::Stay
    }

    fn accept(&mut self, app: &mut FilmcraftApp, ctx: &egui::Context, result: &ParamResult) -> Accepted {
        let fields = &result.fields;
        let request = Request {
            name: clean(fields.text("name").unwrap_or_default()).to_owned(),
            folder: self.folders.then(|| filmcraft_engine::export_tools::expand_home(fields.text("location").unwrap_or_default().trim())),
            script: fields.text("script").map(str::to_owned), // Hyprcut fork: the film folder
            outcome: OnceLock::new(),
        };
        if let Some(reason) = refusal(&*app.session.services, &request) {
            return Accepted::Refused(reason);
        }
        if !app.session.is_dirty() {
            match request.create(app, false) {
                Ok(_) => {
                    request.finish(app, Ok(()));
                    return Accepted::Close;
                }
                // A change the engine applies as the command starts isn't the form's to drop.
                Err(EngineError::UnsavedChanges(_)) => {}
                Err(e) => return Accepted::Refused(e.to_string()),
            }
        }
        let request = Arc::new(request);
        save_prompts::ask_before_create(app, ctx, request.clone());
        self.asked = Some(request);
        Accepted::Later
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_project_can_be_bound() {
        super::super::clip_dialogs::tests::assert_dialog_commands_bindable("New Project", |id| id == "file.newProject", &[]);
    }

    #[test]
    fn a_typed_name_loses_its_spaces_and_extension() {
        for (typed, name) in [
            (" Trailer ", "Trailer"),
            ("Trailer.fcproj", "Trailer"),
            ("Cut v1.2.FCPROJ", "Cut v1.2"),
            ("Door.tokigami", "Door"),
            (".fcproj", ""),
            ("  ", ""),
            ("日本語", "日本語"),
        ] {
            assert_eq!(clean(typed), name, "{typed}");
        }
    }
}
