// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: our own film header, and what other builds do with a `.tokigami` (Jesper Makes fork;
//! AF-6 decided to wait, AF-9 shipped it: `docs/hyprcut/af9-lean-2026-12-18.md`).
//!
//! Since AF-9 a `.tokigami` can be written lean under our own header,
//! `{"format": "tokigami.film", "version": 1, "schema_version": N, ...}`
//! (`filmcraft_format::hyprcut_lean`): defaults left out, times in seconds. It is the default
//! since the ship after the one that brought the reader (film review of 18 Dec 2026: reader first,
//! writer later); `HYPRCUT_LEAN_FILM=off` writes what AF-6 wrote, FilmCraft's envelope laid
//! out, which every build reads. Our reader takes both, and every older `.tokigami` and `.fcproj`.
//!
//! **What other builds do with a lean `.tokigami`** (checked against the code):
//! - Upstream FilmCraft refuses it: its reader (`craft_fcproj_format`) wants
//!   `"format": "filmcraft.project"` and says "not a project". It never opened a `.tokigami` from
//!   its command line or dialog anyway; now its engine's `file.open` refuses one too. File > Save a
//!   FilmCraft Copy (`hyprcut.file.saveFilmCraftCopy`) writes the stock `.fcproj` it opens.
//! - The rollback build on his machine (`rollback-18a2f0e42`, before the upstream merge) reads
//!   schema v19 at most, so it opened no v22 film before this either, `.fcproj` or `.tokigami`.
//! - A Tokigami build from before AF-9 (any jm/main up to `8ad922b4f`)
//!   refuses a lean `.tokigami` the same way upstream does. A rollback with `HYPRCUT_BRANCH` to such
//!   a build needs the FilmCraft copy, or the film saved once with `HYPRCUT_LEAN_FILM=off` first.
//!   The build that brought the reader (`95180952c`, the rollback target of the ship that turned
//!   lean on) opens it.
//! - Our own build with `HYPRCUT_SKIN=off` still reads it (the reader is in the format crate) and
//!   saves a `.tokigami` as stock does, one compact FilmCraft line (lean and layout need the fork on).
//!
//! A `.fcproj` plain save is untouched by all of this: byte for byte what stock writes.

#[cfg(test)]
#[path = "hyprcut_header_format_tests.rs"]
mod tests;
