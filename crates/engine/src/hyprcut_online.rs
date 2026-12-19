//! Hyprcut: Bring Online (Jesper Makes fork).
//!
//! An item made offline keeps its path. When the file is still there, getting it back should be
//! one click, not a trip through Link Media. `hyprcut.media.bringOnline` links each offline item
//! to the file at its own saved path, through `media.relink`, so the same size and fingerprint
//! check applies: a different file at that path is refused, and a missing one is reported, never
//! guessed. All items it brings back are one undo step each, as Link Media makes them.

use filmcraft_project::{ItemId, MediaRef};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always};
use crate::{Result, Session};

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "hyprcut.media.bringOnline",
        label: "Bring Online",
        menu: &[],
        shortcut: None,
        params: r#"{"items":[id]?}  (offline file media; the Project selection when left out)"#,
        enabled: always,
        run: bring_online,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    }]
}

/// Whether `item` is file media that was made offline: the items Bring Online applies to.
pub fn can_bring_online(s: &Session, item: ItemId) -> bool {
    s.project.item(item).and_then(|i| i.as_media()).is_some_and(|m| m.offline && matches!(m.media, MediaRef::File { .. }))
}

/// The file media items made offline, before a command runs: [`note_offline`] compares.
pub fn offline_items(s: &Session) -> Vec<ItemId> {
    s.project.items.keys().copied().filter(|i| can_bring_online(s, *i)).collect()
}

/// After command `id`: name in the log every item it made offline, and say so on screen, so a
/// clip never goes offline without the editor saying which command did it. Hook in
/// `Session::execute` (`lib.rs`).
pub fn note_offline(s: &mut Session, id: &str, before: &[ItemId]) {
    let now: Vec<String> = offline_items(s).into_iter().filter(|i| !before.contains(i)).filter_map(|i| s.project.item(i).map(|it| it.name.clone())).collect();
    let Some(first) = now.first() else { return };
    let label = crate::commands::find(id).map_or(id, |c| c.label);
    log::warn!("made offline by `{id}` ({label}): {}", now.join(", "));
    if matches!(id, "file.open" | "file.revert" | "file.recover" | "edit.undo" | "edit.redo") {
        return;
    }
    let more = if now.len() > 1 { format!(" and {} more", now.len() - 1) } else { String::new() };
    s.toast(format!("{first}{more} went offline ({label}). Right-click > Bring Online puts it back."));
}

fn bring_online(s: &mut Session, p: &Value) -> Result<Value> {
    let items: Vec<ItemId> = match p.get("items").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_u64).map(ItemId).collect(),
        None => s.state.project_selection.clone(),
    };
    let mut online = Vec::new();
    let mut failed = Vec::new();
    let items: Vec<ItemId> = items.into_iter().filter(|i| can_bring_online(s, *i)).collect();
    for item in items {
        let Some(MediaRef::File { path }) = s.project.item(item).and_then(|i| i.as_media()).map(|m| m.media.clone()) else { continue };
        let name = s.project.item(item).map(|i| i.name.clone()).unwrap_or_default();
        let outcome = s
            .media
            .follow(&path)
            .map_err(|why| format!("{path}: {why}"))
            .and_then(|file| s.execute("media.relink", json!({"item": item.0, "path": file, "relinkOthers": false})).map_err(|e| e.to_string()));
        match outcome {
            Ok(_) => online.push(item.0),
            Err(why) => {
                log::warn!("bring online refused for {name}: {why}");
                failed.push(json!({"item": item.0, "name": name, "why": why}));
            }
        }
    }
    if let Some(first) = failed.first() {
        let more = if failed.len() > 1 { format!(" (and {} more)", failed.len() - 1) } else { String::new() };
        s.toast(format!(
            "Couldn't bring {} online{more}: {}. Link Media… finds it elsewhere.",
            first["name"].as_str().unwrap_or("it"),
            first["why"].as_str().unwrap_or("")
        ));
    }
    Ok(json!({"online": online, "failed": failed}))
}

#[cfg(test)]
mod tests {
    use filmcraft_media::DemoScene;
    use serde_json::json;

    use crate::Session;
    use crate::media_test_util::{make_movie, session_with, tmp_dir};

    fn status(s: &mut Session, item: u64) -> String {
        s.execute("media.status", json!({"item": item})).unwrap()[0]["status"].as_str().unwrap_or("").to_string()
    }

    #[test]
    fn a_clip_made_offline_comes_back_from_its_own_path() {
        let root = tmp_dir("bring-online");
        let a = root.join("a.mov");
        make_movie(&a, DemoScene::Aurora, 160, 90, 12);
        let (mut s, items, _) = session_with(&[&a]);
        let id = items[0].0;
        s.execute("media.makeOffline", json!({"items": [id]})).unwrap();
        assert_eq!(status(&mut s, id), "offline");
        let r = s.execute("hyprcut.media.bringOnline", json!({"items": [id]})).unwrap();
        assert_eq!(r["online"], json!([id]));
        assert_ne!(status(&mut s, id), "offline");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_different_file_at_the_path_stays_offline() {
        let root = tmp_dir("bring-online-other");
        let a = root.join("a.mov");
        make_movie(&a, DemoScene::Aurora, 160, 90, 12);
        let (mut s, items, _) = session_with(&[&a]);
        let id = items[0].0;
        s.execute("media.makeOffline", json!({"items": [id]})).unwrap();
        make_movie(&a, DemoScene::CityNight, 320, 180, 30);
        let r = s.execute("hyprcut.media.bringOnline", json!({"items": [id]})).unwrap();
        assert_eq!(r["failed"].as_array().map(Vec::len), Some(1));
        assert_eq!(status(&mut s, id), "offline");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clearing_a_used_clip_says_it_went_offline() {
        let root = tmp_dir("bring-online-clear");
        let a = root.join("a.mov");
        make_movie(&a, DemoScene::Aurora, 160, 90, 12);
        let (mut s, items, _) = session_with(&[&a]);
        let id = items[0].0;
        s.events.clear();
        s.execute("project.delete", json!({"items": [id]})).unwrap();
        assert_eq!(status(&mut s, id), "offline", "Clear on a used clip leaves it offline");
        let told = s.events.iter().any(|e| matches!(e, crate::Event::Toast { message, .. } if message.contains("a.mov") && message.contains("offline")));
        assert!(told, "the editor says which clip went offline");
        s.execute("hyprcut.media.bringOnline", json!({"items": [id]})).unwrap();
        assert_ne!(status(&mut s, id), "offline");
        let _ = std::fs::remove_dir_all(&root);
    }
}
