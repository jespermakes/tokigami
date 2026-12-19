# Tokigami: start here

Read these before you change anything, in this order of authority:

1. `TOKIGAMI-AGENTS.md`: Tokigami's own rules. Only a rule there can override `AGENTS.md`.
2. `AGENTS.md`: FilmCraft's rules, kept word for word. They bind where ours say nothing.
3. `DEVELOPMENT.md`: the how-to. Branches, your first PR, checks, the leak guard, upstream syncs.

Tokigami is a fork of FilmCraft. Inside, the program is still called `filmcraft` and much of our
code `hyprcut`; leave those names alone. Our code goes in our own files (`hyprcut*.rs`), behind
`crate::hyprcut::enabled()`, with one-line hooks into upstream files.

Keep notes from your own setup out of the repo: put them in a `CLAUDE.local.md` (gitignored) or a
folder above the clone. Everything pushed to GitHub is public at once.
