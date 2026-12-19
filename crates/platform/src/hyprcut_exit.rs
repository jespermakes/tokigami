// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut (Jesper Makes fork): end the process at once, without the C library's exit handlers
//! (SAVE-1, 18 Dec 2026).
//!
//! The editor's last step after its window closed and everything was saved, flushed and joined
//! (`main`, when `filmcraft_ui_egui::hyprcut_quit::ends_now` says so). A normal exit runs the handlers every shared
//! library registered, the GPU driver's among them, while the editor's worker threads still run:
//! the driver tore itself down under a frame worker that was still decoding, and the exit never
//! finished (the window closed, the process stayed: 10 of 43 lab runs, then 1 of 20 after the
//! frame workers were made to end first). `_exit` skips those handlers; the system takes back
//! the GPU, the memory and the files as it does for any process.

#[cfg(unix)]
mod sys {
    unsafe extern "C" {
        /// POSIX `_exit` (unistd.h): ends the calling process with `status`, never returns.
        fn _exit(status: std::ffi::c_int) -> !;
    }

    pub fn exit_now(code: i32) -> ! {
        // SAFETY: `_exit` takes an integer, touches no memory of ours and does not return; every
        // thread ends with the process. The caller has already saved and flushed what must last.
        unsafe { _exit(code) }
    }
}

/// End the process now with `code`, skipping the exit handlers on Unix (elsewhere a normal exit).
pub fn exit_now(code: i32) -> ! {
    #[cfg(unix)]
    {
        sys::exit_now(code)
    }
    #[cfg(not(unix))]
    {
        std::process::exit(code)
    }
}
