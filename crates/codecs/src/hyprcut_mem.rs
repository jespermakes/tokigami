// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Hyprcut (Jesper Makes fork): cache budgets that fit the machine.
//!
//! Upstream gives three caches a fixed 1 GB each (decoded frames here, composited plans and
//! monitor images in the UI). On the full cabin film in an 8 GB box on 4 cores they sat full at
//! once and the editor reached the 8 GB cap. A cache here gets a twentieth of the machine's
//! memory, at least 256 MB and never more than upstream's own cap: a machine with 20 GB or more
//! keeps upstream's numbers exactly.
//!
//! `HYPRCUT_RAM_GB` stands in for the machine's memory (a test of a small laptop on a big one).

use std::sync::OnceLock;

const MB: usize = 1 << 20;
const FLOOR: usize = 256 * MB;

/// The memory of this machine in bytes, `None` where it cannot be read.
pub fn machine_bytes() -> Option<usize> {
    static RAM: OnceLock<Option<usize>> = OnceLock::new();
    *RAM.get_or_init(|| {
        if let Some(gb) = std::env::var("HYPRCUT_RAM_GB").ok().and_then(|v| v.trim().parse::<f64>().ok()) {
            return Some((gb * 1024.0 * MB as f64) as usize);
        }
        read_machine_bytes()
    })
}

#[cfg(target_os = "linux")]
fn read_machine_bytes() -> Option<usize> {
    meminfo_total(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(target_os = "macos")]
fn read_machine_bytes() -> Option<usize> {
    let out = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read_machine_bytes() -> Option<usize> {
    None
}

/// `MemTotal` of a `/proc/meminfo` text, in bytes.
fn meminfo_total(text: &str) -> Option<usize> {
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: usize = line.split_whitespace().nth(1)?.parse().ok()?;
    kb.checked_mul(1024)
}

/// The budget for a cache whose upstream cap is `cap` bytes, on a machine with `ram` bytes.
pub fn budget_for(cap: usize, ram: Option<usize>) -> usize {
    ram.map_or(cap, |r| (r / 20).clamp(FLOOR.min(cap), cap))
}

/// The budget for a cache whose upstream cap is `cap` bytes, on this machine.
pub fn cache_budget(cap: usize) -> usize {
    budget_for(cap, machine_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: usize = 1 << 30;

    #[test]
    fn a_big_machine_keeps_upstreams_cap() {
        assert_eq!(budget_for(GB, Some(64 * GB)), GB);
        assert_eq!(budget_for(GB, None), GB);
    }

    #[test]
    fn a_small_machine_gets_less_but_never_below_the_floor() {
        let eight = budget_for(GB, Some(8 * GB));
        assert!(eight < GB && eight > FLOOR);
        assert!(budget_for(GB, Some(16 * GB)) > eight);
        assert_eq!(budget_for(GB, Some(GB)), FLOOR);
    }

    #[test]
    fn meminfo_is_read_in_kilobytes() {
        let text = "MemTotal:       16303316 kB\nMemFree:         1000 kB\n";
        assert_eq!(meminfo_total(text), Some(16_303_316 * 1024));
        assert_eq!(meminfo_total("nothing"), None);
    }
}
