---
title: Install
description: What Tokigami needs, how to install it from the GitHub release, and how to update and remove it.
order: 30
---

# Install Tokigami

**v0.1.0 is out**, the first release, an alpha. It is on
[GitHub](https://github.com/jespermakes/tokigami/releases/latest) with the code.

## What it needs

| | |
|---|---|
| **System** | Omarchy, on x86_64 or aarch64 (ARM, such as an Apple Silicon Mac running Asahi Linux). |
| **Graphics** | A Vulkan driver. Omarchy has one. |
| **Sound** | ALSA, or PipeWire through its ALSA layer. Omarchy has it. |

Anything else is untested, and we would rather say so than guess:

- **Another Arch Linux with Hyprland** should work: the install script is written for it and only
  needs `curl`, `tar` and `sha256sum`. Nobody has tested it yet.
- **Other Linux distributions:** the build comes from a rolling Arch system and needs a recent
  glibc. Older distributions are not a target.
- **aarch64 (ARM), such as an Apple Silicon Mac running Asahi Linux:** the release has an aarch64
  build too, and the install script picks it by itself. It needs glibc 2.39 or newer. It has run on
  Asahi's own kernel in a virtual machine, not yet on a real Mac. If you try it, tell us how it went.
- **macOS and Windows:** no. See the [FAQ](/faq).

## Install from the GitHub release

Download the install script and run it:

```bash
curl -fsSLO https://raw.githubusercontent.com/jespermakes/tokigami/main/packaging/tokigami/install.sh
bash install.sh
```

The two lines can be pasted together. To read the script before it runs, paste the first line on its
own, look at `install.sh` (`less install.sh`, `q` to quit), then run the second.

It installs into your own home folder and never asks for your password. Run it as yourself: it
refuses to run as root.

What it does, in order:

1. Asks GitHub which release is the newest.
2. Downloads `tokigami-<version>-linux-<arch>.tar.gz` and `SHA256SUMS` from that release.
3. Checks the download against `SHA256SUMS`, and stops if they differ. Nothing is installed from
   an unchecked download.
4. Unpacks it to `~/.local/lib/tokigami/releases/<version>/` and points `current` at it.
5. Puts the `tokigami` command in `~/.local/bin`, the icon in `~/.local/share/icons` and the
   launcher entry in `~/.local/share/applications`.
6. Checks that the libraries it needs are on your machine. If one is missing, it tells you the
   line that adds it:

   ```bash
   sudo pacman -S --needed alsa-lib libpulse wayland libxkbcommon vulkan-icd-loader
   ```

   It never runs `pacman` or `sudo` itself.

Then start it from the app launcher (Super+Space, type `tokigami`), or run `tokigami` in a
terminal.

### By hand

You can also download `tokigami-0.1.0-linux-x86_64.tar.gz` (or `tokigami-0.1.0-linux-aarch64.tar.gz`
on ARM) and `SHA256SUMS` from the
[release page](https://github.com/jespermakes/tokigami/releases/latest) yourself, and check it with
`sha256sum -c SHA256SUMS`. Everything is inside it:
unpack it anywhere and run `bin/filmcraft`. (Inside, the program keeps the name of the engine it is
built on. The install script gives you a `tokigami` command for it.)

## Update

Run the script again:

```bash
bash install.sh
```

If you already have the newest release it says so and does nothing. Otherwise it installs the new
one beside the old. The release before stays on disk, so an editor you have open keeps running.
Restart Tokigami to get the new version. The script keeps the two newest releases.

To go back to an older release:

```bash
bash install.sh --version v0.1.0
```

## Uninstall

```bash
bash install.sh --uninstall
```

This removes the program, the `tokigami` and `tokigami-cli` commands, the icon and the launcher
entry. Your films and settings stay in `~/.local/share/tokigami` until you delete that folder
yourself.

## Where your things are

- **Your films** live wherever you save them. Tokigami never moves them.
- **Settings, autosave and crash recovery:** `~/.local/share/tokigami`.
- **Picture caches:** `~/.cache/tokigami`. Safe to delete; they come back.

The settings files in it are named `tokigami-…` (`tokigami-look`, `tokigami-agent.json` and so on).
Builds from before 19 December 2026 named them `hyprcut-…`, the editor's working name. The first
start of a newer build copies each old file to its new name and leaves the old one as it was, so no
setting is lost and an older build still finds its own.

## The AUR, later

An AUR package, `tokigami-bin`, is drafted but not submitted yet. Until then, use the install
script. This page will say when you can install it from the AUR.

## Build it yourself

You need Rust through rustup (it reads the version from `rust-toolchain.toml`), and on Arch also
`pkgconf`, `alsa-lib`, `libpulse`, `wayland` and `libxkbcommon`. Then get the source and build it:

```bash
git clone https://github.com/jespermakes/tokigami
cd tokigami
cargo build --release -p filmcraft -p filmcraft-cli
```

To build the same archive the releases carry:

```bash
packaging/tokigami/build-release.sh OUT_DIR
```

A full build from nothing takes a while: count on a quarter of an hour or more.
