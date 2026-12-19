// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut: the export shows what the preview shows (Jesper Makes fork, 15 Dec 2026).
//!
//! Stock FilmCraft leaves captions out of an export unless Export ▸ Captions says to burn them,
//! while the Preview always draws them. Jesper's rule: what he sees in the Preview goes in the
//! film. So a caption track that is visible in the timeline is burned in, and one he hid with its
//! eye stays out (the renderer already skips a hidden track). The one way to get captions without
//! burning them is a sidecar file (.srt or .vtt), which leaves the picture clean.
//!
//! One hook: `export_tools::spawn_export`, which every sequence export goes through (the export
//! page, Quick Export, the queue, the control port and the CLI).

use filmcraft_export::ExportSettings;

/// Whether the fork's behaviour is on: the one switch, `filmcraft_time::hyprcut_app::fork_on`.
pub fn on() -> bool {
    filmcraft_time::hyprcut_app::fork_on()
}

/// Captions follow the Preview: burned in unless the export writes them as a sidecar file.
pub fn follow_preview(on: bool, settings: &mut ExportSettings) {
    if on {
        settings.burn_captions = settings.caption_sidecar.is_none();
    }
}

/// What an export was asked to make, kept for the export details window (Hyprcut, 16 Dec 2026):
/// the status line says how far, this says what. One hook, in `export_tools::spawn_export`.
#[derive(Clone, Debug)]
pub struct Started {
    /// Which job: the job's own progress, so a second session's job 1 is never this one.
    progress: std::sync::Weak<filmcraft_export::Progress>,
    pub path: String,
    /// `H.264`, `ProRes`, `WAV` (the format's label).
    pub format: String,
    /// Output frame size; None for audio.
    pub size: Option<(u32, u32)>,
    /// Output frames a second.
    pub fps: f64,
    /// The film's length in seconds (the range exported).
    pub seconds: f64,
    pub audio: bool,
    pub at: web_time::Instant,
}

impl Started {
    /// Frames the film has at the output rate.
    pub fn frames(&self) -> u64 {
        (self.seconds * self.fps).round().max(0.0) as u64
    }
}

impl Started {
    /// A note with no job behind it, for tests of what the window shows.
    #[doc(hidden)]
    pub fn for_test(path: &str, seconds: f64, fps: f64) -> Self {
        Self {
            progress: std::sync::Weak::new(),
            path: path.into(),
            format: "H.264".into(),
            size: Some((1920, 1080)),
            fps,
            seconds,
            audio: true,
            at: web_time::Instant::now(),
        }
    }
}

/// The local UTC offset at a unix time, from the app (`apps/filmcraft/src/main.rs`, the same
/// function auto-save names its files with). Unset (tests, the web), no clock time is shown.
static LOCAL_OFFSET: std::sync::OnceLock<fn(i64) -> i32> = std::sync::OnceLock::new();

/// Hook, app start: how to read the local UTC offset.
pub fn set_local_offset(f: fn(i64) -> i32) {
    let _ = LOCAL_OFFSET.set(f);
}

/// When an export with `left` to go ends, on the local clock: `("14:32", 0)`, or `("01:10", 1)`
/// when that is tomorrow. None while the app has not said how to read the local time.
pub fn done_at(left: std::time::Duration) -> Option<(String, i64)> {
    let offset = LOCAL_OFFSET.get()?;
    let now = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).ok()?.as_secs() as i64;
    clock_after(now, left, *offset)
}

/// [`done_at`] from a given unix time.
pub fn clock_after(now: i64, left: std::time::Duration, offset: fn(i64) -> i32) -> Option<(String, i64)> {
    let end = now.checked_add(i64::try_from(left.as_secs()).ok()?)?;
    let local = |t: i64| chrono::DateTime::from_timestamp(t + i64::from(offset(t)), 0).map(|d| d.naive_utc());
    let (start, finish) = (local(now)?, local(end)?);
    Some((finish.format("%H:%M").to_string(), (finish.date() - start.date()).num_days()))
}

static STARTED: std::sync::Mutex<Vec<Started>> = std::sync::Mutex::new(Vec::new());

/// Hook, `spawn_export`: remember what this export makes. Entries of jobs long gone are let go.
pub fn note_start(
    project: &filmcraft_project::Project,
    seq: filmcraft_project::ItemId,
    settings: &ExportSettings,
    progress: &std::sync::Arc<filmcraft_export::Progress>,
) {
    if !on() {
        return;
    }
    let Some(q) = project.sequence(seq) else { return };
    let seconds = filmcraft_export::export_range(project, seq, settings).map_or(0.0, |r| r.duration.seconds());
    let fps = settings.frame_rate.unwrap_or(q.settings.frame_rate).as_f64();
    let audio_only = settings.format.is_audio_only();
    let size = (!audio_only).then(|| {
        settings.frame_size.unwrap_or_else(|| {
            let k = if settings.scale > 0.0 { settings.scale } else { 1.0 };
            ((q.settings.width as f32 * k).round() as u32, (q.settings.height as f32 * k).round() as u32)
        })
    });
    let entry = Started {
        progress: std::sync::Arc::downgrade(progress),
        path: settings.path.clone(),
        format: settings.format.label().to_string(),
        size,
        fps,
        seconds,
        audio: settings.include_audio || audio_only,
        at: web_time::Instant::now(),
    };
    let mut all = STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    all.retain(|s| s.progress.strong_count() > 0);
    all.push(entry);
}

/// What the export with this progress was asked to make, if it went through [`note_start`].
pub fn started(progress: &std::sync::Arc<filmcraft_export::Progress>) -> Option<Started> {
    let all = STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    all.iter().find(|s| std::ptr::eq(s.progress.as_ptr(), std::sync::Arc::as_ptr(progress))).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clock time an export ends at is local, and says when it is another day.
    #[test]
    fn the_end_is_on_the_local_clock_and_says_when_it_is_tomorrow() {
        let two_hours: fn(i64) -> i32 = |_| 7200;
        let utc: fn(i64) -> i32 = |_| 0;
        let evening = 1_797_379_200 + 21 * 3600; // 16 Dec 2026, 21:00 UTC
        let (here, _) = clock_after(evening, std::time::Duration::from_secs(600), two_hours).unwrap();
        let (there, _) = clock_after(evening, std::time::Duration::from_secs(600), utc).unwrap();
        assert_ne!(here, there, "the offset moves the clock");
        let (_, today) = clock_after(evening, std::time::Duration::from_secs(600), utc).unwrap();
        let (_, later) = clock_after(evening, std::time::Duration::from_secs(4 * 3600), utc).unwrap();
        assert_eq!((today, later), (0, 1));
    }

    #[test]
    fn captions_are_burned_unless_they_go_to_a_sidecar() {
        let mut s = ExportSettings::default();
        follow_preview(true, &mut s);
        assert!(s.burn_captions);

        let mut s = ExportSettings { caption_sidecar: Some("srt".into()), burn_captions: true, ..Default::default() };
        follow_preview(true, &mut s);
        assert!(!s.burn_captions);

        // the fork switched off: stock behaviour, the setting as given
        let mut s = ExportSettings::default();
        follow_preview(false, &mut s);
        assert!(!s.burn_captions);
    }
}
