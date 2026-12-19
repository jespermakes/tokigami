---
title: Install
description: What Tokigami needs, how to install it from the GitHub release, and how to update and remove it.
order: 30
---

# Install Tokigami

**The download is coming with the first release.** Tokigami is not public yet. When the first
release (v0.1.0) is out, this page gets the download line, and the commands below work as written.

## What it needs

| | |
|---|---|
| **System** | Omarchy, on x86_64. That is what Tokigami is made on and for. |
| **Graphics** | A Vulkan driver. Omarchy has one. |
| **Sound** | ALSA, or PipeWire through its ALSA layer. Omarchy has it. |

Anything else is untested, and we would rather say so than guess:

- **Another Arch Linux with Hyprland** should work: the install script is written for it and only
  needs `curl`, `tar` and `sha256sum`. Nobody has tested it yet.
- **Other Linux distributions:** the build comes from a rolling Arch system and needs a recent
  glibc. Older distributions are not a target.
- **aarch64 (ARM):** the editor builds and runs on aarch64, and the install script accepts it, but
  the first release carries an x86_64 build only. Build it from source for now (below).
- **macOS and Windows:** no. See the [FAQ](/faq).

## Install from the GitHub release

The first release puts the install script on GitHub, and its download line goes here that day.
There is nothing to download before it. Then: download the script, read it, run it:

```bash
less install.sh
bash install.sh
```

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

You can also download the `.tar.gz` from the release page yourself. Everything is inside it:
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

(`hyprcut` was the editor's working name. The folders keep it so nothing breaks.)

## The AUR, later

An AUR package, `tokigami-bin`, is drafted but not submitted. It comes after the first release.
Until then, use the install script. This page will say when you can install it from the AUR.

## Build it yourself

You need Rust through rustup (it reads the version from `rust-toolchain.toml`), and on Arch also
`pkgconf`, `alsa-lib`, `libpulse`, `wayland` and `libxkbcommon`. Then, in the source folder:

```bash
cargo build --release -p filmcraft -p filmcraft-cli
```

To build the same archive the releases carry:

```bash
packaging/tokigami/build-release.sh OUT_DIR
```

A full build from nothing takes a while: count on a quarter of an hour or more.
