//! Hyprcut fork: which film file the interface offers.
//!
//! With the skin on, a new film and Save As default to `.tokigami`, and the open and save
//! dialogs list films under "Tokigami film", taking `.tokigami` and `.fcproj` alike. The bytes
//! are the same either way (`filmcraft_engine::hyprcut_format`). A plain save keeps the film's
//! own path, so an `.fcproj` stays an `.fcproj` until he chooses Save As. With the skin off,
//! every answer here is stock: `.fcproj` and "FilmCraft Project".

use craft::host::PickRequest;
use filmcraft_engine::hyprcut_format::{EXT, EXTS, STOCK_EXT};

/// The extension a new film or a Save As gets, without the dot.
pub fn save_ext() -> &'static str {
    save_ext_for(crate::hyprcut::enabled())
}

fn save_ext_for(skin: bool) -> &'static str {
    if skin { EXT } else { STOCK_EXT }
}

/// The extensions the film dialogs list.
pub fn open_exts() -> &'static [&'static str] {
    open_exts_for(crate::hyprcut::enabled())
}

fn open_exts_for(skin: bool) -> &'static [&'static str] {
    if skin { &EXTS } else { &[STOCK_EXT] }
}

/// The name of the film type in dialogs and the recent list.
pub fn label() -> &'static str {
    if crate::hyprcut::enabled() { tl!("Tokigami film") } else { tl!("FilmCraft Project") }
}

/// `name` as a film file name: `name.tokigami` with the skin on.
pub fn file_name(name: &str) -> String {
    format!("{name}.{}", save_ext())
}

/// The film's file name as the Project panel's trail shows it: the file it is saved in (an
/// `.fcproj` stays `door.fcproj`), or what a save would call it.
pub fn shown_name(path: Option<&str>, name: &str) -> String {
    let saved = path.filter(|_| crate::hyprcut::enabled()).and_then(|p| std::path::Path::new(p).file_name());
    saved.map_or_else(|| file_name(name), |n| n.to_string_lossy().into_owned())
}

/// The Type column's text in the recent list for a film extension, `None` for anything else.
pub fn kind(ext: &str) -> Option<&'static str> {
    filmcraft_engine::hyprcut_format::is_film_ext(ext).then(label)
}

/// The film filter on a request (open, or a save that names its own file).
pub fn film_filter(request: PickRequest) -> PickRequest {
    with_filter(request, crate::hyprcut::enabled(), label())
}

/// The film filter and suggested extension on a save request.
pub fn save_filter(request: PickRequest) -> PickRequest {
    let skin = crate::hyprcut::enabled();
    with_filter(request, skin, label()).suggested_extension(save_ext_for(skin))
}

fn with_filter(request: PickRequest, skin: bool, label: &str) -> PickRequest {
    request.filter(label, open_exts_for(skin))
}

/// File > Save a FilmCraft Copy: a save dialog for a `.fcproj` (named after the film), then the
/// engine command, which writes the stock file and leaves the open film as it is.
pub(crate) fn filmcraft_copy_dialog(app: &mut crate::FilmcraftApp, ctx: &egui::Context) -> Result<serde_json::Value, String> {
    let request = PickRequest::save("project")
        .filter(tl!("FilmCraft Project"), &[STOCK_EXT])
        .suggested_extension(STOCK_EXT)
        .file_name(format!("{}.{STOCK_EXT}", app.session.project.name))
        .save_as(true);
    app.pick_save(ctx, request, "/projects", move |app, picked| {
        let path = match &picked {
            craft::host::Picked::Paths(paths) => paths.first().map(|p| p.to_string_lossy().into_owned()),
            craft::host::Picked::Saved { path, .. } => Some(path.to_string_lossy().into_owned()),
            _ => None,
        };
        let Some(path) = path else { return };
        let cmd = filmcraft_engine::hyprcut_filmcraft_copy::ID;
        let r = app.session.execute(cmd, serde_json::json!({"path": path})).map_err(|e| e.to_string());
        match r {
            Ok(_) => crate::menus::saved_status(app, cmd, &path),
            Err(e) => app.ui.status = e,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_film_filter_takes_both_extensions() {
        let request = with_filter(PickRequest::open("project"), true, "Tokigami film");
        let exts = &request.filters[0].extensions;
        assert!(exts.iter().any(|e| e == "tokigami") && exts.iter().any(|e| e == "fcproj"), "{exts:?}");
        let stock = with_filter(PickRequest::open("project"), false, "FilmCraft Project");
        assert!(!stock.filters[0].extensions.iter().any(|e| e == "tokigami"), "stock stays stock");
    }
}
