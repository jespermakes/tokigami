# Licences: what may come into Tokigami

Binding through `AGENTS.md` rules 34 and 35. Adding a licence to a list here is a Tokigami RFC.

Tokigami is MIT OR Apache-2.0. Everything that comes in must let us keep it that way. The lists
below are the licences the code and assets already carry; a new one is weighed before it lands.

## Code and Rust dependencies

**Allowed**, alone or in combination:

MIT, MIT-0, Apache-2.0 (also with the LLVM exception), BSD-1-Clause, BSD-2-Clause, BSD-3-Clause,
ISC, Zlib, BSL-1.0, Unlicense, CC0-1.0, Unicode-3.0, NCSA, IJG, CDLA-Permissive-2.0.

**Allowed as an unmodified dependency only:** MPL-2.0. Its file-level copyleft stays inside the
crate. A change to an MPL-2.0 file is shared under MPL-2.0.

**A choice of licences** (`A OR B`) is fine when one of the choices is allowed. We take the allowed
one, even when another choice is GPL or LGPL.

**Not allowed:** GPL, LGPL or AGPL as the only choice, SSPL, any licence that forbids commercial
use or forbids changes, and code with no licence at all.

## Fonts and other assets

**Allowed:** the code licences above, OFL-1.1, CC0-1.0, CC-BY-4.0 (with the credit it asks for),
Ubuntu-font-1.0, and works in the public domain (say where that is shown, with a link).
**Not allowed:** CC-BY-SA or CC-BY-NC for anything we ship, and anything with
no licence. Every asset has its sidecar `.attribution` file and its row in `ATTRIBUTION.md`
(`clean-room.md`).

The ArtCraft name, wordmark and logos are the ArtCraft Team's trademarks, not open source. Their
licence (FilmCraft's `docs/brand/LICENSE-brand.txt`) says a modified version must remove them, so
Tokigami carries none: no ArtCraft logo or mark file comes into this repository, and FilmCraft and
the ArtCraft team are credited in plain text only (start screen, About, `NOTICE`).

## A new dependency

1. Check its licence, and the licences of what it pulls in, against the lists above.
2. If all are on them: add it, and say in the PR which licences it brings.
3. If one is not: leave the dependency out and open a Tokigami RFC to add the licence. It comes in
   only after the RFC is merged.

Anything you are unsure of: ask in the issue first.
