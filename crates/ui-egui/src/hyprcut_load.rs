//! Hyprcut controlled load (Jesper Makes fork): the UI frame meter.
//!
//! A compositor calls a window "not responding" when it does not answer a ping for some seconds,
//! and the window answers only between frames. So the number that matters while a film opens is
//! the longest time the UI thread spent in one frame. The meter measures two things:
//!
//! - a **span**: from the start of the logic pass to the end of the UI pass that follows it. Always
//!   on; it is what the "ready" line reports as the longest frame of a load.
//! - a **gap**: from one logic pass to the next, only with `HYPRCUT_PULSE_MS=16` in the
//!   environment (the bench): a thread asks for a repaint that often, so the loop never idles and
//!   a gap also holds what a span misses (egui's paint, texture uploads, the swap).
//!
//! `perf.stats` carries both under `hyprcut` (`tools/bench/loadbench.py` reads them).
//!
//! The meter sees every pass of a run, however long: each kind keeps running totals over all its
//! passes (count, longest, a 1 ms histogram for percentiles) that never fill, and a ring of its
//! latest long moments with their times. Until 19 Dec it kept the first 4000 long moments and then
//! stopped, and the gaps of the lamp gate's growing timeline filled that about 5 minutes into an
//! 8 minute run: its heaviest landings went unmeasured and the gate passed blind
//! (our design notes on the load meter, 19 Dec 2026). A reader that wants a window subtracts two reads
//! of the totals, and `dropped` says whether the ring still holds every long moment of it.

use std::collections::VecDeque;
use std::sync::Mutex;

use serde_json::{Value, json};
use web_time::{Instant, SystemTime, UNIX_EPOCH};

/// Frames at least this long are kept with their time, for the bench.
const KEEP_MS: f64 = 30.0;
/// The latest long spans kept with their time. Spans are what the gates judge, and few: a whole
/// lamp run makes about ten.
const RING_SPANS: usize = 20_000;
/// The latest long gaps kept with their time. With the bench's 16 ms pulse on the lab's software
/// renderer a big film makes up to 23 a second, so these are the recent ones; the totals hold all.
const RING_GAPS: usize = 4_000;
/// Histogram buckets of 1 ms; the last one holds every pass this long or longer.
const HIST_MS: usize = 250;

/// Running totals of one kind (spans or gaps) over every pass since the editor started.
struct Totals {
    count: u64,
    longest_ms: f64,
    sum_ms: f64,
    /// `hist[i]`: passes of `i` to `i + 1` ms; the last bucket is open-ended.
    hist: Vec<u64>,
    /// Long moments that fell out of the ring (the totals still count them).
    dropped: u64,
    /// `(unix seconds at the end, milliseconds)` of the latest long moments, oldest first.
    ring: VecDeque<(f64, f64)>,
    cap: usize,
}

impl Totals {
    fn new(cap: usize) -> Self {
        Self { count: 0, longest_ms: 0.0, sum_ms: 0.0, hist: vec![0; HIST_MS + 1], dropped: 0, ring: VecDeque::new(), cap }
    }

    fn record(&mut self, at: f64, ms: f64) {
        self.count += 1;
        self.longest_ms = self.longest_ms.max(ms);
        self.sum_ms += ms;
        // `as` saturates: a negative or huge `ms` lands in the first or last bucket
        let bucket = (ms.max(0.0) as usize).min(HIST_MS);
        if let Some(b) = self.hist.get_mut(bucket) {
            *b += 1;
        }
        if ms >= KEEP_MS {
            if self.ring.len() >= self.cap {
                self.ring.pop_front();
                self.dropped += 1;
            }
            self.ring.push_back((at, ms));
        }
    }

    /// The smallest bucket edge at or above which `q` of the passes fall, in milliseconds.
    fn percentile(&self, q: f64) -> f64 {
        let want = (self.count as f64 * q).ceil();
        let mut seen = 0u64;
        for (i, n) in self.hist.iter().enumerate() {
            seen += n;
            if seen as f64 >= want && seen > 0 {
                return if i == HIST_MS { self.longest_ms } else { ((i + 1) as f64).min(self.longest_ms) };
            }
        }
        0.0
    }

    fn to_json(&self) -> Value {
        let over = |ms: usize| self.hist.iter().skip(ms).sum::<u64>();
        json!({
            "count": self.count,
            "longestMs": self.longest_ms,
            "sumMs": self.sum_ms,
            "over30": over(30),
            "over100": over(100),
            "p50": self.percentile(0.50),
            "p95": self.percentile(0.95),
            "p99": self.percentile(0.99),
            "hist": self.hist,
            "kept": self.ring.len(),
            "dropped": self.dropped,
            "oldestKept": self.ring.front().map(|r| r.0),
        })
    }
}

struct Meter {
    /// When the current logic pass began (cleared by the end of the UI pass).
    begun: Option<Instant>,
    /// When the last logic pass began, for gaps.
    last_beat: Option<Instant>,
    pulse: bool,
    pulse_started: bool,
    frames: u64,
    spans: Totals,
    gaps: Totals,
    /// The longest span since [`take_longest`] was last called.
    longest_ms: f64,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            begun: None,
            last_beat: None,
            pulse: false,
            pulse_started: false,
            frames: 0,
            spans: Totals::new(RING_SPANS),
            gaps: Totals::new(RING_GAPS),
            longest_ms: 0.0,
        }
    }
}

static METER: Mutex<Option<Meter>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Meter) -> R) -> R {
    let mut g = METER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Meter::default))
}

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn keep(m: &mut Meter, at: f64, ms: f64, gap: bool) {
    if gap { m.gaps.record(at, ms) } else { m.spans.record(at, ms) }
}

/// Start of a logic pass (`app.rs`, `logic`).
pub fn frame_begin(ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let now = Instant::now();
    let start_pulse = with(|m| {
        if let Some(last) = m.last_beat.replace(now)
            && m.pulse
        {
            keep(m, unix_now(), now.duration_since(last).as_secs_f64() * 1e3, true);
        }
        m.begun = Some(now);
        !std::mem::replace(&mut m.pulse_started, true)
    });
    if start_pulse {
        start_pulse_thread(ctx);
    }
    log_repaint_causes(ctx);
}

/// With `HYPRCUT_REPAINT_LOG=1`: once a second, write to stderr how many frames ran and which
/// lines asked for the redraws (egui's own record). An idle window should run no frames at all;
/// this finds what keeps one awake.
fn log_repaint_causes(ctx: &egui::Context) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("HYPRCUT_REPAINT_LOG").is_some()) {
        return;
    }
    static SEEN: Mutex<(Option<Instant>, u32, Vec<String>)> = Mutex::new((None, 0, Vec::new()));
    let mut g = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    g.1 += 1;
    let events: Vec<String> = ctx.input(|i| {
        let mut e: Vec<String> = i.events.iter().map(|e| format!("{e:?}").chars().take(60).collect()).collect();
        if i.pointer.is_moving() || i.pointer.any_down() {
            e.push("pointer".into());
        }
        e
    });
    for c in ctx.repaint_causes().into_iter().map(|c| c.to_string()).chain(events) {
        if !g.2.contains(&c) {
            g.2.push(c);
        }
    }
    let now = Instant::now();
    if g.0.is_none_or(|t| now.duration_since(t).as_secs_f64() >= 1.0) {
        eprintln!("hyprcut-repaint: {} frames, causes: {}", g.1, g.2.join(" | "));
        *g = (Some(now), 0, Vec::new());
    }
}

/// End of the UI pass (`app.rs`, `ui`).
pub fn frame_end() {
    if !crate::hyprcut::enabled() {
        return;
    }
    with(|m| {
        if let Some(t) = m.begun.take() {
            let ms = t.elapsed().as_secs_f64() * 1e3;
            m.frames += 1;
            m.longest_ms = m.longest_ms.max(ms);
            keep(m, unix_now(), ms, false);
        }
    });
}

/// The longest span since the last call, in milliseconds; the next call starts from zero.
pub fn take_longest() -> f64 {
    with(|m| std::mem::take(&mut m.longest_ms))
}

#[cfg(not(target_arch = "wasm32"))]
fn start_pulse_thread(ctx: &egui::Context) {
    let Some(ms) = std::env::var("HYPRCUT_PULSE_MS").ok().and_then(|v| v.parse::<u64>().ok()).filter(|ms| *ms > 0) else { return };
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-pulse".into()).spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            ctx.request_repaint();
        }
    });
    if spawned.is_ok() {
        with(|m| m.pulse = true);
    }
}

#[cfg(target_arch = "wasm32")]
fn start_pulse_thread(_: &egui::Context) {}

/// `perf.stats` hook: the meter as JSON, or null with the skin off.
pub fn stats() -> Value {
    if !crate::hyprcut::enabled() {
        return Value::Null;
    }
    with(|m| {
        let imports = crate::hyprcut_import_ahead::waiting_count();
        let mut v = meter_json(m);
        v["importsWaiting"] = json!(imports);
        v["premiere"] = crate::hyprcut_premiere::panel_state();
        v["accessTree"] = crate::hyprcut_access_tree::stats();
        v["now"] = json!(unix_now());
        v
    })
}

/// The meter's own part of `perf.stats`: `slow` (the kept long moments, oldest first, as before
/// 19 Dec) and `totals` (every pass, per kind).
fn meter_json(m: &Meter) -> Value {
    let mut slow: Vec<(f64, f64, &str)> =
        m.spans.ring.iter().map(|(t, ms)| (*t, *ms, "span")).chain(m.gaps.ring.iter().map(|(t, ms)| (*t, *ms, "gap"))).collect();
    slow.sort_by(|a, b| a.0.total_cmp(&b.0));
    let slow: Vec<Value> = slow.into_iter().map(|(t, ms, kind)| json!({"t": t, "ms": ms, "kind": kind})).collect();
    json!({
        "frames": m.frames,
        "pulse": m.pulse,
        "keepMs": KEEP_MS,
        "histMs": HIST_MS,
        "slow": slow,
        "totals": {"span": m.spans.to_json(), "gap": m.gaps.to_json()},
    })
}

// ------------------------------------------------------------------ media opener
//
// Upstream opens a media file the first time something asks for its source, and the timeline's
// waveform request asks on the UI thread for every clip it draws: one file open and its index
// read per clip, in the frame. Here every media file of the film is opened on worker threads,
// the ones near the playhead first, and the waveform request waits for them
// ([`not_open_yet`], the hook in `panels/timeline/waveforms.rs`).

#[cfg(not(target_arch = "wasm32"))]
mod opener {
    use std::collections::{HashSet, VecDeque};
    use std::sync::{Arc, Condvar, Mutex, PoisonError};

    use filmcraft_engine::project::{ItemId, ItemKind, MediaRef, Project};

    use crate::FilmcraftApp;

    /// Files opened side by side. A cold network drive answers several at once; more than a few
    /// only makes a spinning disk seek.
    const WORKERS: usize = 4;

    #[derive(Default)]
    pub(super) struct State {
        /// The media pool this state is about (its address): a new project has a new pool.
        pool: usize,
        generation: u64,
        queue: VecDeque<ItemId>,
        queued: HashSet<ItemId>,
        opened: HashSet<ItemId>,
        pub(super) total: usize,
        pub(super) done: usize,
        pub(super) running: usize,
        job: Option<(Arc<Project>, Arc<filmcraft_engine::MediaPool>, Arc<dyn filmcraft_engine::Services>)>,
        ctx: Option<egui::Context>,
        workers: bool,
    }

    pub(super) static STATE: Mutex<Option<State>> = Mutex::new(None);
    static WAKE: Condvar = Condvar::new();

    pub(super) fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        let mut g = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        f(g.get_or_insert_with(State::default))
    }

    /// The film's file media, the clips of the open sequence first, nearest the playhead first.
    pub(super) fn order(app: &FilmcraftApp) -> Vec<ItemId> {
        let project = &app.session.project;
        let is_file =
            |id: ItemId| project.item(id).is_some_and(|i| matches!(&i.kind, ItemKind::Media(m) if !m.offline && matches!(m.media, MediaRef::File { .. })));
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        if let Some(seq) = app.session.active_sequence() {
            let playhead = app.session.playhead();
            let mut near: Vec<(i64, ItemId)> = seq
                .video_tracks
                .iter()
                .chain(&seq.audio_tracks)
                .flat_map(|t| &t.items)
                .map(|it| {
                    let (a, b) = (it.start.0, it.start.0.saturating_add(it.duration.0));
                    let away = if playhead.0 < a { a - playhead.0 } else { (playhead.0 - b).max(0) };
                    (away, it.item)
                })
                .collect();
            near.sort_unstable();
            out.extend(near.into_iter().map(|n| n.1).filter(|id| is_file(*id) && seen.insert(*id)));
        }
        out.extend(project.items.keys().copied().filter(|id| is_file(*id) && seen.insert(*id)));
        out
    }

    /// A worker's claim on one item: let go when it drops, also when the open panics, so the
    /// count of running workers never strands (SP-09).
    struct Claim {
        item: ItemId,
        generation: u64,
        opened: bool,
    }

    impl Drop for Claim {
        fn drop(&mut self) {
            let ctx = with(|s| {
                s.running = s.running.saturating_sub(1);
                if s.generation == self.generation {
                    s.done += 1;
                    if self.opened {
                        s.queued.remove(&self.item);
                        s.opened.insert(self.item);
                    }
                }
                s.ctx.clone()
            });
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        }
    }

    fn worker() {
        loop {
            let (item, generation, (project, pool, services)) = {
                let mut g = STATE.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    let s = g.get_or_insert_with(State::default);
                    if let (Some(item), Some(job)) = (s.queue.front().copied(), s.job.clone()) {
                        s.queue.pop_front();
                        s.running += 1;
                        break (item, s.generation, job);
                    }
                    g = WAKE.wait(g).unwrap_or_else(PoisonError::into_inner);
                }
            };
            let mut claim = Claim { item, generation, opened: false };
            // the drive is asked here, off the UI thread; the pool keeps the opened source. A
            // panic is logged by the hook; the item stays not open (its clip shows no waveform
            // rather than the UI thread trying the file) and the worker goes on.
            let open = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = pool.source_for(&project, item, &*services);
                crate::hyprcut_media_index::settle(); // Hyprcut: keep or let go of the index bytes
            }));
            claim.opened = open.is_ok();
        }
    }

    /// Per frame: a new film starts a new round; an edited project is handed to the workers.
    pub(super) fn tick(app: &FilmcraftApp, ctx: &egui::Context) {
        let pool = Arc::as_ptr(&app.session.media) as usize;
        let fresh = with(|s| s.pool != pool);
        let list = if fresh { order(app) } else { Vec::new() };
        let start = with(|s| {
            if fresh {
                s.pool = pool;
                s.generation += 1;
                s.opened.clear();
                s.queued = list.iter().copied().collect();
                s.total = list.len();
                s.done = 0;
                s.queue = list.into();
            }
            if s.job.as_ref().is_none_or(|j| !Arc::ptr_eq(&j.0, &app.session.project) || !Arc::ptr_eq(&j.1, &app.session.media)) {
                s.job = Some((app.session.project.clone(), app.session.media.clone(), crate::hyprcut_media_index::wrap(app)));
            }
            s.ctx = Some(ctx.clone());
            let queued = !s.queue.is_empty();
            (queued && !std::mem::replace(&mut s.workers, true), queued)
        });
        if start.0 {
            for i in 0..crate::hyprcut_media_index::workers(app, WORKERS) {
                let _ = std::thread::Builder::new().name(format!("hyprcut-open-{i}")).spawn(worker);
            }
        }
        // the workers sleep until there is an item to open: waking them every frame only cost
        // four context switches a frame (SP-09)
        if start.1 {
            WAKE.notify_all();
        }
    }

    /// Whether `item`'s file is still to be opened by a worker; asking moves it to the front.
    pub(super) fn not_open_yet(app: &FilmcraftApp, item: ItemId) -> bool {
        let pool = Arc::as_ptr(&app.session.media) as usize;
        let wait = with(|s| {
            if s.pool != pool {
                return true; // a film opened this frame: the round starts next frame
            }
            if s.opened.contains(&item) {
                return false;
            }
            if s.queued.insert(item) {
                s.total += 1;
            } else if let Some(at) = s.queue.iter().position(|q| *q == item) {
                s.queue.remove(at);
            } else {
                return true; // a worker has it now
            }
            s.queue.push_front(item);
            true
        });
        if wait {
            WAKE.notify_one();
        }
        wait
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn hyprcut_a_panicking_open_lets_go_of_its_worker() {
            let item = ItemId(3);
            with(|s| {
                *s = State { generation: 7, running: 1, total: 1, ..State::default() };
                s.queued.insert(item);
            });
            let open = std::panic::catch_unwind(|| {
                let _claim = Claim { item, generation: 7, opened: false };
                panic!("a decoder panicked");
            });
            assert!(open.is_err());
            with(|s| {
                assert_eq!(s.running, 0, "the worker count does not strand");
                assert_eq!(s.done, 1, "the progress line still ends");
                assert!(!s.opened.contains(&item), "the item is not taken for open");
            });
        }
    }
}

/// Per frame (from `hyprcut_brand::tick`): keep the media opener going for the open film.
pub fn tick_media(app: &crate::FilmcraftApp, ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        opener::tick(app, ctx);
        peaks::set_playing(app.playback.playing);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, ctx);
}

/// Hook in `request_peaks` (`panels/timeline/waveforms.rs`): true while `item`'s file has not
/// been opened by a worker yet, so the UI thread must not ask for its source (that would open
/// the file in the frame). Always false with the skin off.
pub fn not_open_yet(app: &crate::FilmcraftApp, item: filmcraft_engine::project::ItemId) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    if crate::hyprcut::enabled() {
        return opener::not_open_yet(app, item);
    }
    let _ = (app, item);
    false
}

/// Media files opened so far and in all for the open film, and whether a worker is still at it.
pub fn media_progress() -> (usize, usize, bool) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        opener::with(|s| (s.done.min(s.total), s.total, s.done < s.total || s.running > 0))
    }
    #[cfg(target_arch = "wasm32")]
    (0, 0, false)
}

// ------------------------------------------------------------------ waveform workers
//
// Upstream starts one thread per waveform, each decoding a whole file's sound: 244 threads on
// 244 files of a network drive at once for the cabin film. Here a few workers take them, the
// newest request first (what the timeline shows now).

#[cfg(not(target_arch = "wasm32"))]
mod peaks {
    use std::sync::{Condvar, Mutex, PoisonError};

    use std::sync::atomic::{AtomicBool, Ordering};

    type Job = Box<dyn FnOnce() + Send>;
    static JOBS: Mutex<(Vec<Job>, usize)> = Mutex::new((Vec::new(), 0));
    static WAKE: Condvar = Condvar::new();
    /// While the film plays, only the first worker takes new jobs: on a four-core laptop two
    /// workers decoding whole files' sound took half the cores the picture needed.
    static PLAYING: AtomicBool = AtomicBool::new(false);

    pub(super) fn set_playing(playing: bool) {
        if PLAYING.swap(playing, Ordering::Relaxed) && !playing {
            WAKE.notify_all();
        }
    }

    fn workers() -> usize {
        std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8)
    }

    fn worker(index: usize) {
        loop {
            let job = {
                let mut g = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    let wait = index > 0 && PLAYING.load(Ordering::Relaxed);
                    if !wait && let Some(job) = g.0.pop() {
                        break job;
                    }
                    g = if wait {
                        // a stopped playback wakes the waiting workers; the timeout is a backstop
                        WAKE.wait_timeout(g, std::time::Duration::from_millis(500)).unwrap_or_else(PoisonError::into_inner).0
                    } else {
                        WAKE.wait(g).unwrap_or_else(PoisonError::into_inner)
                    };
                }
            };
            // a job that panics must not take the worker with it
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        }
    }

    pub(super) fn spawn(job: Job) {
        let start = {
            let mut g = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
            g.0.push(job);
            let want = workers();
            let start = want.saturating_sub(g.1);
            g.1 = want;
            start
        };
        let running = workers() - start;
        for i in running..running + start {
            let _ = std::thread::Builder::new().name(format!("hyprcut-peaks-{i}")).spawn(move || worker(i));
        }
        // all, not one: a worker paused for playback would swallow the wake-up meant for the first
        WAKE.notify_all();
    }
}

/// Hook in `request_peaks`: run a waveform job on one of a few workers (its own thread with the
/// skin off, as upstream).
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_peaks(job: impl FnOnce() + Send + 'static) {
    if crate::hyprcut::enabled() {
        peaks::spawn(Box::new(job));
    } else {
        std::thread::spawn(job);
    }
}

// ------------------------------------------------------------------ launch

/// Read the list of system fonts on a thread, from the first line of `main`. The theme needs it
/// in the first UI frame (a face for Chinese, Korean and Thai file names) and reading it there
/// made that frame about 0.3 s long; started here it is done before the window is.
pub fn warm_fonts() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = std::thread::Builder::new().name("hyprcut-fonts".into()).spawn(|| {
            filmcraft_text::fonts::scan_system();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_keeps_the_longest_frame_and_starts_again() {
        with(|m| {
            m.longest_ms = 0.0;
            m.longest_ms = m.longest_ms.max(12.0).max(80.0).max(3.0);
        });
        assert!(take_longest() >= 80.0);
        assert!(take_longest() < 80.0, "taking it starts a new measurement");
    }

    #[test]
    fn a_run_longer_than_the_old_cap_still_reports_its_late_passes() {
        // the lamp gate's shape: a flood of long gaps from the start, a few long spans late
        let mut m = Meter::default();
        let old_cap: u32 = 4000;
        for i in 0..(old_cap * 3) {
            keep(&mut m, f64::from(i) * 0.02, 35.0, true);
            keep(&mut m, f64::from(i) * 0.02, 12.0, false);
        }
        let late = f64::from(old_cap * 3) * 0.02;
        keep(&mut m, late, 41.0, false);
        keep(&mut m, late + 1.0, 33.0, false);
        let v = meter_json(&m);
        let slow = v["slow"].as_array().expect("slow");
        let late_spans: Vec<f64> = slow.iter().filter(|e| e["kind"] == "span" && e["t"].as_f64() >= Some(late)).filter_map(|e| e["ms"].as_f64()).collect();
        assert_eq!(late_spans.len(), 2, "the late long spans are kept with their times");
        let spans = &v["totals"]["span"];
        assert!(spans["longestMs"].as_f64() >= Some(41.0), "the longest span is the late one");
        assert_eq!(spans["over30"], 2);
        assert!(spans["count"].as_u64() > Some(u64::from(old_cap)), "every pass is counted");
        let gaps = &v["totals"]["gap"];
        assert!(gaps["over30"].as_u64() > Some(u64::from(old_cap)), "every long gap is counted, past the ring");
        assert!(gaps["dropped"].as_u64() > Some(0), "the reader is told the ring let go of old gaps");
        assert!(slow.last().and_then(|e| e["t"].as_f64()) >= Some(late), "the newest moments are kept, not the oldest");
    }

    #[test]
    fn percentiles_come_from_every_pass() {
        let mut t = Totals::new(10);
        for _ in 0..90 {
            t.record(0.0, 5.5);
        }
        for _ in 0..10 {
            t.record(0.0, 60.0);
        }
        assert!(t.percentile(0.5) < 10.0);
        assert!(t.percentile(0.95) > 50.0, "the slow tenth shows in the 95th percentile");
        assert!(t.percentile(0.95) <= t.longest_ms);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn waveform_jobs_all_run_on_the_workers() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, mpsc};
        let ran = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();
        for _ in 0..40 {
            let (ran, tx) = (ran.clone(), tx.clone());
            peaks::spawn(Box::new(move || {
                ran.fetch_add(1, Ordering::Relaxed);
                let _ = tx.send(());
            }));
        }
        for _ in 0..40 {
            rx.recv_timeout(std::time::Duration::from_secs(20)).expect("every job runs");
        }
        assert_eq!(ran.load(Ordering::Relaxed), 40);
    }
}
