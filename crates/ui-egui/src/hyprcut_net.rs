// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: no way to FilmCraft's or ArtCraft's servers, with the skin on or off (REL-25).
//!
//! FilmCraft links to the ArtCraft Discord, getartcraft.com and its own GitHub repository, and its
//! updater asks a catalog on getartcraft.com (signed with ArtCraft's key) for FilmCraft releases.
//! Tokigami is its own project: a copy of it never calls those servers and never shows their
//! addresses, so none of this follows `crate::hyprcut::enabled()` (`HYPRCUT_SKIN=off` is a
//! developer's look at stock, not a way back to upstream's services).
//!
//! Upstream files take their addresses from here through one-line hooks: the constants in
//! `links.rs` and `panels/keyboard.rs`, the updater identity in `lib.rs`, the updater switch in
//! `updates_ui.rs`. [`upstream`] is the net under all of them: `links::drain_open_requests` drops
//! any request for such an address (through `hyprcut_names::blocked_link`).
//!
//! The updater stays off: craft-update finds releases through ArtCraft's signed catalog and installs
//! AppImages, packages and MSIs, while Tokigami ships plain tarballs (`packaging/tokigami`) that
//! `install.sh` updates. Pointing it at our repository would still ask getartcraft.com first.

/// The website.
pub const SITE: &str = "https://tokigami.org";
/// The manual on the website.
pub const MANUAL: &str = "https://tokigami.org/manual";
/// The source repository.
pub const REPO: &str = "https://github.com/jespermakes/tokigami";
/// Where a problem is reported.
pub const ISSUES: &str = "https://github.com/jespermakes/tokigami/issues";
/// The documentation folder in the repository.
pub const DOCS: &str = "https://github.com/jespermakes/tokigami/tree/main/docs";
/// The Lined Script guide.
pub const LINED_SCRIPT_HELP: &str = "https://github.com/jespermakes/tokigami/blob/main/docs/lined-script.md";

/// Tokigami has no community Discord: the stock Discord button and Home's community footer are not
/// drawn, skin or not.
pub const STOCK_COMMUNITY: bool = false;

/// Whether the built-in updater may run. Never: see the module notes.
pub const UPDATER: bool = false;

/// What a manual update check answers.
pub const NO_UPDATER: &str = "Tokigami does not update itself.";

/// The identity the updater code is built with. It never checks (see [`UPDATER`]); should anything
/// still ask, it names our repository, not FilmCraft's.
#[cfg(not(target_arch = "wasm32"))]
pub const UPDATE_IDENTITY: craft::update::app::App = craft::update::app::App {
    developer: "Jesper Makes",
    ..craft::update::app::App::new("tokigami", "Tokigami", "Video editor for Omarchy", "jespermakes/tokigami")
};

/// Pieces of the addresses of FilmCraft's and ArtCraft's own services.
pub const UPSTREAM: [&str; 5] = ["discord.gg/artcraft", "getartcraft.com", "artcraft.ai", "github.com/storytold", "storytold.ai"];

/// True when `url` leads to one of FilmCraft's or ArtCraft's own services.
pub fn upstream(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    UPSTREAM.iter().any(|h| url.contains(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_addresses_are_not_upstream_and_theirs_are() {
        for ours in [SITE, MANUAL, REPO, ISSUES, DOCS, LINED_SCRIPT_HELP] {
            assert!(!upstream(ours), "{ours}");
        }
        for theirs in ["https://discord.gg/artcraft", "https://GetArtCraft.com/apps/filmcraft", "https://github.com/storytold/filmcraft/issues"] {
            assert!(upstream(theirs), "{theirs}");
        }
    }

    /// With the skin off (as in every unit test) the updater still never checks, and its identity
    /// is ours: nothing can ask for FilmCraft's releases.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn the_updater_never_checks_with_the_skin_off() {
        assert!(!crate::hyprcut::enabled(), "unit tests run with the skin off");
        assert!(!crate::UPDATE_APP.repo.contains("storytold") && !upstream(&crate::UPDATE_APP.repo_url()));
        let mut app = crate::FilmcraftApp::new(filmcraft_engine::Session::default(), &egui::Context::default());
        assert!(crate::updates_ui::check(&mut app).is_err(), "a manual check is refused");
    }
}
