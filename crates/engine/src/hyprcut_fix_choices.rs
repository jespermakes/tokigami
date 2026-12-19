//! Tokigami: the choices a fix was last run with, per film (Jesper Makes fork, 17 Dec 2026).
//!
//! Fix the sound and Fix the colours ask first (talking head or voice-over, duck the music, take
//! the colour cast off). What he picked for a film is what the card offers the next time he opens
//! that film, and what an agent gets when it runs the fix without saying. Kept in
//! `tokigami-fix-choices.json` in the data folder, keyed by the film's path. A film never saved has
//! no path to key on: it gets the suggestion each time, and the card keeps what he set while it is open. The file is small and on the machine's own disk, never on `/mnt`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde_json::{Map, Value};

use crate::Session;

const FILE: &str = crate::hyprcut_settings::FIX_CHOICES;
/// Films remembered at most; the oldest go first.
const KEEP: usize = 400;

fn file(s: &Session) -> Option<PathBuf> {
    let dir = match &s.persistence {
        Some(p) => p.data_dir.clone(),
        None => s.presets.library_dir()?.parent()?.to_path_buf(),
    };
    Some(dir.join(FILE))
}

/// What each file holds, read once and then kept here, so a choice just made is what the next
/// read gets while the writer still has it (AG-05: the file is written off the UI thread).
static MEMORY: Mutex<BTreeMap<PathBuf, Map<String, Value>>> = Mutex::new(BTreeMap::new());

fn read_disk(f: &Path) -> Map<String, Value> {
    f.parent()
        .and_then(|d| crate::hyprcut_settings::read(d, FILE).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// `{"films": {path: {tool: choices}}, "order": [path, ...]}` as kept on disk.
fn with_all<R>(f: &Path, act: impl FnOnce(&mut Map<String, Value>) -> R) -> R {
    let mut memory = MEMORY.lock().unwrap_or_else(PoisonError::into_inner);
    let all = memory.entry(f.to_path_buf()).or_insert_with(|| read_disk(f));
    act(all)
}

/// Waits (at most `max`) until every queued write is on disk; false when it timed out.
pub fn flush(max: std::time::Duration) -> bool {
    crate::hyprcut_settings::flush(max)
}

/// The choices `tool` (`sound`, `colors`) was last run with on the open film; None for a film it
/// never ran on.
pub fn get(s: &Session, tool: &str) -> Option<Value> {
    let path = s.path.as_ref()?;
    let f = file(s)?;
    with_all(&f, |all| all.get("films").and_then(|x| x.get(path)).and_then(|x| x.get(tool)).cloned())
}

/// Remember `choices` for `tool` on the open film; a film never saved is not remembered. Kept in
/// memory at once; the file is written on the writer thread (a failed write is logged).
pub fn put(s: &Session, tool: &str, choices: Value) -> std::io::Result<()> {
    let Some(path) = s.path.clone() else { return Ok(()) };
    let Some(f) = file(s) else { return Ok(()) };
    let bytes = with_all(&f, |all| {
        let films = all.entry("films").or_insert_with(|| Value::Object(Map::new()));
        if !films.is_object() {
            *films = Value::Object(Map::new());
        }
        if let Some(films) = films.as_object_mut() {
            let film = films.entry(path.clone()).or_insert_with(|| Value::Object(Map::new()));
            if let Some(film) = film.as_object_mut() {
                film.insert(tool.to_string(), choices);
            }
        }
        // the newest film last; the oldest forgotten past KEEP
        let mut order: Vec<String> =
            all.get("order").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        order.retain(|p| *p != path);
        order.push(path);
        while order.len() > KEEP {
            let old = order.remove(0);
            if let Some(films) = all.get_mut("films").and_then(Value::as_object_mut) {
                films.remove(&old);
            }
        }
        all.insert("order".into(), Value::Array(order.into_iter().map(Value::String).collect()));
        serde_json::to_vec_pretty(&Value::Object(all.clone())).map_err(std::io::Error::other)
    })?;
    crate::hyprcut_settings::keep(f, bytes);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_choice_is_kept_per_film_and_survives_a_new_session() {
        let dir = std::env::temp_dir().join(format!("hyprcut-fix-choices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = Session::default();
        a.presets.set_dir(&dir);
        a.path = Some("/mnt/x/door.fcproj".into());
        put(&a, "sound", json!({"talkingHead": true})).unwrap();
        assert_eq!(get(&a, "sound"), Some(json!({"talkingHead": true})), "kept at once, before the writer is done");
        assert!(flush(std::time::Duration::from_secs(10)), "the writer puts it on disk");
        // a new process: nothing in memory, read from the file
        MEMORY.lock().unwrap().remove(&file(&a).unwrap());

        let mut b = Session::default();
        b.presets.set_dir(&dir);
        b.path = Some("/mnt/x/door.fcproj".into());
        assert_eq!(get(&b, "sound"), Some(json!({"talkingHead": true})), "the same film, a new session");
        assert_eq!(get(&b, "colors"), None, "another tool has its own");
        b.path = Some("/mnt/x/cabin.fcproj".into());
        assert_eq!(get(&b, "sound"), None, "another film starts from the suggestion");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
