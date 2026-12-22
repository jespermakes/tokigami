//! Hyprcut's defaults for a clip that lands on the timeline (Jesper Makes fork).
//!
//! Stock FilmCraft puts a clip in at 100 percent: a 4K clip in a 1080 sequence shows its middle
//! quarter, with no word about it. Stock also has the cure, Settings ▸ Media ▸ Default Media
//! Scaling, off by default. Hyprcut turns it on ("Set to frame size": the clip's Motion scale is
//! set so the whole picture fits, and stays his to change, so a punch in still has all the
//! pixels). The engine applies it in the one place every clip goes through (`place_item`), so it
//! covers `timeline.place`, a drag from the bin, insert and overwrite, paste and the quick
//! import's place.
//!
//! The default is given once per data folder and then never again, so the setting stays his: a
//! line in `tokigami-defaults` in the data folder records that it was given.

use std::path::Path;

use filmcraft_engine::Session;
use serde_json::json;

/// The preference and the value Hyprcut starts with.
pub const SCALING_KEY: &str = "media.defaultMediaScaling";
pub const SCALING: &str = "setToFrameSize";

/// One line per default already given in this data folder.
const GIVEN_FILE: &str = filmcraft_engine::hyprcut_settings::DEFAULTS;
const SCALING_GIVEN: &str = "media-scaling";

/// Give Hyprcut's defaults to this session's data folder, once. The desktop app calls it at
/// start, after the preferences are loaded. Does nothing with the skin off.
pub fn apply_defaults(session: &mut Session) {
    if !crate::hyprcut::enabled() {
        return;
    }
    if let Some(dir) = session.prefs_path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf) {
        crate::hyprcut_look::load_from(&dir); // the Tokigami look or Omarchy's, as kept
        crate::hyprcut_busy::load_from(&dir); // the busy mark, as kept
        crate::hyprcut_record_tab::load_from(&dir); // the Record tab kept or following the film
        crate::hyprcut_start::load_from(&dir); // Start's steps folded or open
        apply_defaults_in(session, &dir);
    }
}

/// [`apply_defaults`] for the data folder `dir`. A scaling other than stock's default is a choice
/// already made and is left alone; so is stock's once the default has been given. (Stock's default
/// was `none` up to 0.21.1 and is `fitOversized` since upstream 89195e233: it shrinks a bigger
/// clip as ours does, but leaves a smaller one small. Ours stays, merge of 16 Dec 2026.)
pub fn apply_defaults_in(session: &mut Session, dir: &Path) {
    let file = dir.join(GIVEN_FILE);
    let given = filmcraft_engine::hyprcut_settings::read_text(dir, GIVEN_FILE);
    if given.lines().any(|l| l.trim() == SCALING_GIVEN) {
        return;
    }
    let stock = filmcraft_engine::autosave::Preferences::default().media.default_media_scaling;
    if session.prefs.media.default_media_scaling == stock
        && let Err(e) = session.execute("prefs.set", json!({"key": SCALING_KEY, "value": SCALING}))
    {
        log::warn!("hyprcut: default media scaling not set: {e}");
        return;
    }
    // at start, beside the reads above: written whole here, so the next start never gives it again
    if let Err(e) = filmcraft_engine::hyprcut_settings::write(&file, format!("{given}{SCALING_GIVEN}\n").as_bytes()) {
        log::warn!("hyprcut: {}: {e}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_project::{ItemId, ParamValue};

    /// A session with its preferences in `dir` and an empty 1920x1080 sequence.
    fn session(dir: &Path) -> Session {
        let mut s = Session::default();
        s.prefs_path = Some(dir.join("preferences.json"));
        s.execute("file.newSequence", json!({"name": "film", "width": 1920, "height": 1080, "fps": 25, "video": 1, "audio": 1})).unwrap();
        s
    }

    fn still(s: &mut Session, dir: &Path, name: &str, w: u32, h: u32) -> ItemId {
        let path = dir.join(name);
        std::fs::write(&path, {
            let img = image::RgbaImage::from_raw(w, h, vec![128; (w * h * 4) as usize]).unwrap();
            let mut png = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
            png
        })
        .unwrap();
        let r = s.execute("file.import", json!({"paths": [path.to_string_lossy()]})).unwrap();
        ItemId(r["items"][0].as_u64().unwrap())
    }

    /// Place `item` at the end of the sequence and return its Motion scale in percent.
    fn placed_scale(s: &mut Session, item: ItemId) -> f64 {
        let end = s.active_sequence().unwrap().duration();
        let r = s.execute("timeline.place", json!({"item": item.0, "track": "V1", "time": end.0})).unwrap();
        let clip = filmcraft_project::ClipId(r["clips"][0].as_u64().unwrap());
        let it = s.active_sequence().unwrap().find_item(clip).unwrap().1.clone();
        assert!(!it.scale_to_frame, "the fit is a Motion scale he can change, not a rasterised resize");
        match it.effect("motion").unwrap().params["scale"].value {
            ParamValue::Float(v) => v,
            ref other => panic!("scale is {other:?}"),
        }
    }

    #[test]
    fn a_bigger_clip_is_fitted_and_a_matching_one_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = session(dir.path());
        let big = still(&mut s, dir.path(), "uhd.png", 3840, 2160);
        let same = still(&mut s, dir.path(), "hd.png", 1920, 1080);
        let stock = placed_scale(&mut s, big);
        apply_defaults_in(&mut s, dir.path());
        let fitted = placed_scale(&mut s, big);
        // stock fits a bigger clip too since upstream 89195e233, so the check is against full size
        assert!(fitted < 100.0 && fitted <= stock, "a 4K clip in a 1080 sequence comes in smaller than full size, got {fitted}");
        assert!((fitted * 3840.0 / 100.0 - 1920.0).abs() < 1.0, "the whole width is in the frame, got {fitted} percent");
        assert_eq!(placed_scale(&mut s, same), 100.0, "a clip the size of the sequence is untouched");
        // the choice outlives the session
        let saved = filmcraft_engine::autosave::Preferences::load(&dir.path().join("preferences.json"));
        assert_eq!(saved.media.default_media_scaling, SCALING);
    }

    #[test]
    fn the_default_is_given_once_and_his_own_choice_stays() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = session(dir.path());
        apply_defaults_in(&mut s, dir.path());
        assert_eq!(s.prefs.media.default_media_scaling, SCALING);
        // he turns it back to stock's: the next start leaves it there
        let stock = filmcraft_engine::autosave::Preferences::default().media.default_media_scaling;
        s.execute("prefs.set", json!({"key": SCALING_KEY, "value": stock})).unwrap();
        apply_defaults_in(&mut s, dir.path());
        assert_eq!(s.prefs.media.default_media_scaling, stock);

        // a folder where he already chose the other scaling keeps it
        let other = tempfile::tempdir().unwrap();
        let mut s = session(other.path());
        s.execute("prefs.set", json!({"key": SCALING_KEY, "value": "scaleToFrameSize"})).unwrap();
        apply_defaults_in(&mut s, other.path());
        assert_eq!(s.prefs.media.default_media_scaling, "scaleToFrameSize");
    }
}
