# Releasing Tokigami

A release is a `vX.Y.Z` tag on `main`. The tag starts `.github/workflows/tokigami-release.yml`,
which builds the Linux x86_64 and aarch64 archives, writes `SHA256SUMS`, makes build provenance
attestations and attaches the archives, `SHA256SUMS` and `install.sh` to a **draft** release.
Nothing goes public until a maintainer reads the draft and presses publish.

What goes into which kind of release (minor, patch, 1.0) is in
[`DEVELOPMENT.md`](../DEVELOPMENT.md#releases-and-versions). This file is the checklist.

## Rules that do not bend

- **Tags are never moved or deleted.** A tag that went wrong gets a new number, not a second try
  under the same one. That is why the dry run and the release candidate come first.
- **One version.** The version lives in `[workspace.package] version` in the root `Cargo.toml`.
  `packaging/tokigami/check-version.sh` checks that everything else that names a version agrees
  with it; the workflow runs the same script and stops when it does not.
- **Strict semver tags only:** `v0.2.0` or `v0.2.0-rc.1`. The workflow refuses anything else.
  A candidate's tag sits on a commit whose version is already the final one (`0.2.0`): its archives
  are named after the tag (`tokigami-0.2.0-rc.1-linux-x86_64.tar.gz`), the programs in them say
  `tokigami 0.2.0`, and the release is a prerelease, so the plain install line does not pick it up.
- **Releases come from `main`.** The workflow refuses a tag whose commit is not on `main`, or whose
  required checks are not green. Green is not enough by itself: CI passes a docs-only push without
  building, so `scripts/release_gate.py` also looks for the run that really built and tested this
  source, on the commit or on the nearest one before it from which only docs changed. When it finds
  none, run `tokigami-ci` by hand on `main` (Actions, Run workflow) and wait for it.
- **Jesper signs the tags** with his own key (`git tag -s`). Setting up that key is his job, not
  part of this checklist.

## The checklist

Copy it into the release PR's description and tick it off there. The examples use `0.2.0`.

1. **Pick the number.** Minor or patch, by the rules in `DEVELOPMENT.md`.
2. **Set the version** on the release PR's branch, cut from `next`:

   ```sh
   cargo xtask version                 # prints the current version
   cargo xtask version set 0.2.0       # updates Cargo.toml and Cargo.lock
   packaging/tokigami/check-version.sh # every place that names a version agrees
   ```

3. **Write the changelog.** In `CHANGELOG.md`, rename `## Unreleased` to `## v0.2.0 (YYYY-MM-DD)`,
   put a new empty `## Unreleased` above it, and write what a user will notice, in plain words.
   The workflow compares the tag with the first version heading in this file.
4. **Open the release PR from `next` into `main`** (`Release: Tokigami v0.2.0`). It merges like any
   other PR: checks green, read by a second person when there is one.
5. **Dry run.** After the merge, start the release workflow by hand on `main` (Actions, Run
   workflow: the `workflow_dispatch` trigger). It builds both archives and runs every check, but
   makes no release. Read its warnings too: what the release gate only warns about here stops a
   tag. Do not tag before this run is green and has none.
6. **Release candidate for the test machines.** Tag the merge commit on `main` as a prerelease and
   push the tag:

   ```sh
   git switch main && git pull --ff-only
   git tag -s v0.2.0-rc.1 -m "Tokigami v0.2.0-rc.1"
   git push origin v0.2.0-rc.1
   ```

   The workflow makes a draft. Publish it as a prerelease, install it on the test machines with
   the install line and `--version v0.2.0-rc.1`, and cut real work in it for a day. A fault means a
   fix through `next` and `main`, then `v0.2.0-rc.2`; never move `rc.1`.
7. **Final tag**, on the same commit as the last good candidate:

   ```sh
   git tag -s v0.2.0 -m "Tokigami v0.2.0"
   git push origin v0.2.0
   ```

8. **Read the draft release.** Two archives, `SHA256SUMS` and `install.sh` are attached. Cut the
   generated notes down to what a user cares about, with the changelog section on top. Check the
   provenance of what you downloaded:

   ```sh
   gh release download v0.2.0 -R jespermakes/tokigami -D /tmp/tg-v0.2.0
   cd /tmp/tg-v0.2.0 && sha256sum -c SHA256SUMS
   gh attestation verify tokigami-0.2.0-linux-x86_64.tar.gz -R jespermakes/tokigami
   ```

9. **Try the draft's archive on a test machine.** `install.sh` only fetches published releases, so
   unpack the downloaded archive and run `bin/tokigami` from it: `--version` says `tokigami 0.2.0`; open
   a film, play it, cut, save, reopen. The install path itself was tried on the candidate, built
   from the same commit.
10. **Publish** the draft, once `tokigami-site-check` is green on `main` too: the app links to the
    site, and step 12 cannot deploy a site that fails it. The release workflow does not check this. The README's install line now gives users this release. Run the install
    line once on a test machine to see the update arrive.
11. **Merge `main` back into `next`**, in a PR, so `next` carries the version and the changelog
    heading.
12. **Deploy the site** from `main`, so the install page and the roadmap name the new release:

    ```sh
    git switch main && git pull --ff-only
    site/deploy.sh --prod
    ```

    `site/deploy.sh` refuses production from anything but a clean checkout of `origin/main`.
13. **Say it is out**, with the release link, where people asked for it.

## When something goes wrong

- **The workflow fails on a tag.** Fix it through a PR, then tag the next number (`rc.2`, or the
  next patch). The broken tag stays; its draft may be deleted, the tag may not.
- **A published release has a bad fault.** Ship a patch release. Say so in the bad release's notes;
  do not delete it, people have installed it.
- **The site deploy went wrong.** `site/.deploy-log` lists every deploy with its commit and URL.
  Check out the last good commit and deploy it with the override `site/deploy.sh --help` names.
