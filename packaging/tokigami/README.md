# Tokigami packaging

How a Tokigami release is put together and installed on Omarchy (or any Arch Linux with Hyprland),
x86_64 and aarch64.

## Install

```bash
curl -fsSLO https://raw.githubusercontent.com/jespermakes/tokigami/main/packaging/tokigami/install.sh
bash install.sh
```

Each release also carries its own copy of `install.sh`, listed in that release's `SHA256SUMS`:
`https://github.com/jespermakes/tokigami/releases/latest/download/install.sh`.

`install.sh` installs into your home folder (`~/.local/lib/tokigami`, `~/.local/bin/tokigami`, the
launcher entry and the `.tokigami` file type in `~/.local/share`) and never asks for a password.
Run it again to update; `--version vX.Y.Z` installs or rolls back to that release; `--uninstall`
removes the program and keeps your films and settings. `bash install.sh --help` says the rest.

## Checking a download

`install.sh` stops when the archive does not match the release's `SHA256SUMS`. That proves the file
is the one the release lists, not who made it. Releases from v0.2.0 on also carry a build
provenance attestation made by the release workflow on GitHub, so you can check that a file was
built from this repository by that workflow:

```bash
gh attestation verify tokigami-0.2.0-linux-x86_64.tar.gz --repo jespermakes/tokigami
gh attestation verify install.sh --repo jespermakes/tokigami
```

With `gh` installed, `install.sh` runs that check itself and warns when it fails;
`TOKIGAMI_REQUIRE_ATTESTATION=1 bash install.sh` makes a failed or impossible check stop the install.

## Files here

- `install.sh`: the installer users run.
- `build-release.sh`: packs the two binaries, licences (`LICENSE-*`, `NOTICE`,
  `THIRD_PARTY_NOTICES.md`), the desktop entry, the MIME type and the icons into
  `tokigami-<version>-linux-<arch>.tar.gz` with `SHA256SUMS`. `--prebuilt DIR` packs binaries that are
  already built.
- `check-version.sh`: the one version (the workspace `version` in `Cargo.toml`) and every place that
  must agree with it: `CHANGELOG.md`, the app's version constant, the PKGBUILD and the tag. The
  tag of a release candidate (`v0.2.0-rc.1`) agrees with the version it is a candidate for (`0.2.0`).
- `tests/test-install.sh`: installs, updates, rolls back and removes against a local stand-in for
  GitHub in a scratch home. With no arguments it uses tiny fake archives (seconds); with
  `--archive-dir DIR` it tests real archives. The release workflow runs it on both.
- `aur/`: a draft PKGBUILD template and `render-pkgbuild.sh`, which fills it from a release's
  `SHA256SUMS`. Not submitted to the AUR.
- `com.jespermakes.tokigami.desktop`, `com.jespermakes.tokigami.mime.xml`: the launcher entry and the
  `.tokigami` file type.

The release steps are in `docs/releasing.md`.
