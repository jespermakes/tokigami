// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut (Jesper Makes fork): ADR 0002 on Linux (SP-08, 19 Dec 2026). The threads of an export,
//! Render Previews or proxy job ([`filmcraft_export::on_own_threads`]) get a `nice` of
//! [`NICE`], so when the machine is busy the monitors, the audio and the UI get the cores first;
//! when it is idle the job still has every core (a nice thread is only weighted lower, never kept
//! off a free core).
//!
//! Linux passes a thread's nice value on to the threads it creates. What such a thread creates
//! for the job (its decoders) should wait with it. What it would create for everyone is codecs'
//! shared decode pool, made on first use: [`crate::register`] makes it at start-up, on the main
//! thread, so it never starts lowered.
//!
//! `setpriority(PRIO_PROCESS, tid, n)` with a thread id changes only that thread on Linux.

/// The nice value of a background job thread: weighted about a tenth of a normal thread under
/// contention, so playback keeps its frames while an export runs.
pub const NICE: i32 = 10;

mod sys {
    use std::ffi::c_int;

    /// `PRIO_PROCESS` (sys/resource.h): `who` is a process id; on Linux a thread id names that thread.
    pub const PRIO_PROCESS: c_int = 0;

    unsafe extern "C" {
        /// glibc `gettid` (unistd.h, glibc 2.30): the calling thread's id. Never fails.
        fn gettid() -> c_int;
        /// POSIX `setpriority` (sys/resource.h).
        fn setpriority(which: c_int, who: u32, prio: c_int) -> c_int;
        /// POSIX `getpriority` (sys/resource.h).
        fn getpriority(which: c_int, who: u32) -> c_int;
    }

    pub fn own_tid() -> u32 {
        // SAFETY: `gettid` takes nothing, reads and writes no memory of ours and cannot fail.
        let tid = unsafe { gettid() };
        u32::try_from(tid).unwrap_or(0)
    }

    pub fn set_nice(tid: u32, nice: c_int) -> std::io::Result<()> {
        // SAFETY: `setpriority` takes three plain integers and changes only the scheduling weight
        // of the thread `tid` names (the caller's own); it touches no memory of ours.
        let r = unsafe { setpriority(PRIO_PROCESS, tid, nice) };
        if r == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }

    pub fn nice_of(tid: u32) -> c_int {
        // SAFETY: as `set_nice`: plain integers in, an integer out, no memory of ours touched.
        unsafe { getpriority(PRIO_PROCESS, tid) }
    }
}

/// Lower the calling thread to [`NICE`]. A thread the system refuses stays as it was, and the
/// error says why. A thread already at [`NICE`] or lower is left alone.
pub fn lower_current_thread() -> std::io::Result<()> {
    let tid = sys::own_tid();
    if tid == 0 {
        return Err(std::io::Error::other("no thread id"));
    }
    if sys::nice_of(tid) >= NICE {
        return Ok(()); // raising it back would need a privilege, and the job waits anyway
    }
    sys::set_nice(tid, NICE)
}

/// Install [`lower_current_thread`] as the background-thread hook, and make codecs' shared decode
/// pool now, from this (normal) thread: made by a job thread, it would start lowered for good.
pub fn register() {
    filmcraft_codecs::warm_decode_pool();
    filmcraft_export::register_background_thread_start(|| {
        if let Err(e) = lower_current_thread() {
            log::debug!("could not lower a background thread's priority: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_lowers_only_the_calling_thread() {
        let here = sys::nice_of(sys::own_tid());
        let lowered = std::thread::spawn(move || {
            lower_current_thread().expect("a thread may lower itself");
            sys::nice_of(sys::own_tid())
        })
        .join()
        .expect("thread");
        assert_eq!(lowered, NICE.max(here), "the job thread is lowered");
        assert_eq!(sys::nice_of(sys::own_tid()), here, "the thread that started it is not");
    }
}
