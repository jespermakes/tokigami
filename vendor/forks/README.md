# Forks we build from

FilmCraft built on storytold's forks of egui, winit and cpal, and craft-libs on two more
(craft-ai-integrations, winprint.rs). Tokigami builds them from here instead, so a build needs no
repository of theirs. Each crate is the `cargo vendor` copy of the commit FilmCraft `27a505393` and
craft-libs `a754ce614e` used: its `Cargo.toml` is the self-contained one Cargo writes when it
packages a crate; every other file is byte for byte the source (`vendor/SOURCES.toml`,
`scripts/vendor-verify.py`). The repository's licence files sit next to each fork's crates.

| Folder | Source | Crates | Used for |
|---|---|---|---|
| `egui/` | storytold/egui `c4550042e0` | ecolor, eframe, egui, egui-wgpu, egui-winit, egui_glow, egui_kittest, emath, epaint, epaint_default_fonts | the whole interface |
| `winit/` | storytold/winit `3fd7ae6476` | winit | windows and input |
| `cpal/` | storytold/cpal `46a1628163` | cpal (with its Windows-only asio-sys manifest) | audio output |
| `craft-ai-integrations/` | storytold/craft-ai-integrations `d94a3593ad` | craft-ai-agents | the agent app list in craft-control |
| `winprint.rs/` | storytold/winprint.rs `ec99944368`, `74f630be45` | winprint, craft-winprint-gdi | Windows printing in craft-print; never built on Linux, here so the lockfile resolves offline |

These are our code now: change them here, list the changed file under `patched` in
`vendor/SOURCES.toml` with the reason, and run `scripts/vendor-verify.py`. Left out of the copies:
upstream CI folders, winit's documentation pictures and example data, and winprint's test data
(Windows-only tests).
