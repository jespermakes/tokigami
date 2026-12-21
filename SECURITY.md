# Security

Please report a vulnerability privately, never in a public issue, pull request or discussion.

Use GitHub's private vulnerability report on this repository:
[Report a vulnerability](https://github.com/jespermakes/tokigami/security/advisories/new).
If that does not work for you, write to hello@jespermakes.com.

Say what you found, how to reproduce it, and which version (Help › About shows it).

## What happens after you report

Tokigami is made by two people, so these are targets, not a service promise. If we are going to
miss one, we say so in the report.

| Step | Target |
|---|---|
| We confirm we got it | within 3 days |
| We tell you whether we can reproduce it and how serious we think it is | within 14 days |
| A fixed release, for a problem we confirmed | within 90 days, sooner for anything that runs code or reads files it should not |
| The advisory is published | when the fixed release is out, or at 90 days if it is not fixed by then, unless you agree to wait longer |

Who answers: Jesper (`@jespermakes`) first, Cameron (`@cameronlockey`) when Jesper is away or the
report is about something Jesper set up (`MAINTAINERS.md`). GitHub tells Jesper about a new report,
and Jesper adds Cameron to it. If you have heard nothing after 3 days, write to Cameron at the address
on [the `@cameronlockey` profile](https://github.com/cameronlockey).

## How we fix it in private (for maintainers)

The normal workflow (issue, public branch, PR) would publish the problem before the fix, so a
security fix never takes that route.

1. **Keep it in the advisory.** Talk only in the draft security advisory GitHub opened for the
   report. Add the reporter to it if they want to follow along. No issue, no public branch, no
   commit message that names the problem.
2. **Fix it in the advisory's private fork.** On the advisory page, start a temporary private
   fork. Branch there from `main` (the last release), and make the fix with a test that fails
   without it. Keep commit subjects neutral until the advisory is public.
3. **Check it by hand.** CI does not run in the private fork. Run the checks `AGENTS.md` lists for
   the crates you changed on your own machine, on x86_64 and, when the fix touches anything
   machine-specific, aarch64. The other maintainer reads the whole diff; for a security fix that
   reader is a person, not an agent.
4. **Release.** Merge the fix from the advisory into `main`, tag a patch release, and merge `main`
   into `next` right away (`DEVELOPMENT.md`, "Urgent fix"). The release notes say a security
   problem was fixed and link the advisory.
5. **Publish the advisory** with the affected and fixed versions, credit to the reporter if they
   want it, and a CVE if GitHub assigns one. Then tell the reporter.

## Supported versions

Tokigami is 0.x. Fixes go into the latest release only.

## Problems that are also in FilmCraft

Tokigami is a fork of FilmCraft. If the problem is in code we share with FilmCraft, tell us: we
report it to FilmCraft privately through their own security policy, agree a date with them, and
publish ours on that date. You are welcome to report it to them yourself as well.
