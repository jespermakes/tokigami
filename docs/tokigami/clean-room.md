# Clean room: how Tokigami learns from other editors

Binding through `TOKIGAMI-AGENTS.md` T25, in place of the craft-contrib clean-room standard that
`AGENTS.md` rules 23 and 24 link. Changing this file is a Tokigami RFC.

We learn from every editor there is. We copy from none of them. Tokigami must stay something we
are free to give away under MIT OR Apache-2.0, and one copied file can take that away.

## Never

- **Copy another product's code, assets or wording.** Not a function, not an icon, not a menu label
  taken word for word, not a sentence from its manual.
- **Read GPL, LGPL or AGPL source.** That includes Kdenlive, MLT and Shotcut. If you have read it
  for a feature, someone else writes that feature's code. Reading a project's licence file, its
  public docs or its file format from files you made yourself is fine.
- **Do both sides yourself.** The person (or agent) who runs a closed, paid editor to study it does
  not write the code for that feature, and the one who writes the code does not run that editor
  or read its installed files.

## Allowed

- **Using another editor and describing what it does**, in your own words, as a behaviour
  write-up: what the user does, what they see, what comes out. No code, no screenshots of its
  interface in the repo, no copied text. The write-up goes in the issue or the PR.
- **Public file format specifications and published papers.** Say which one in the PR.
- **Reading a file format from files you made** with that program yourself, to learn the format.
  The program's own files and install are off limits (above).
- **Code under a licence on our list** (`licences.md`), with its source and licence written in the
  PR and kept with the code.

## Assets and fixtures

Every asset (icon, picture, sound, font, sample media) and every test fixture is our own work or
comes under a licence on our list. Its provenance goes in the same change that adds it: a sidecar
`X.attribution` next to the file and a row in `ATTRIBUTION.md` (author, source, licence).
`cargo xtask assets` checks both. Test media is generated (`cargo xtask fixtures`) where it can be.
Never real footage, voices or music of anyone who did not agree to it.

## Names

Feature names a user meets are our own words, never another company's product or feature name
(`AGENTS.md` rule 22).

## When you are not sure

Stop and ask in the issue before you write the code. Unwinding a copy after it merged is far more
work than asking.
