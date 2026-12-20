// Tokigami's people, from the one list in contributors/people.toml (its [tokigami.<login>] tables).
// assemble.mjs puts them on /people where docs/site/people.md says <!-- people -->.
//
// Consent first (AGENTS.md rule 20): a person whose consent_source is empty is left out. With
// TG_SHOW_PENDING=1 (a local preview) they are shown marked "waiting for consent", and
// check.mjs refuses to deploy a page that carries that mark.

import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export const PENDING_MARK = 'tg-pending';

// The [tokigami.<login>] tables, in file order. Only what people.toml's comment allows: plain
// one-line `key = "value"` strings. Anything else in those tables is a problem, not a guess.
export function readPeople(repo) {
  const text = readFileSync(join(repo, 'contributors/people.toml'), 'utf8');
  const people = [];
  const problems = [];
  let current = null;
  for (const [i, raw] of text.split(/\r?\n/).entries()) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const head = line.match(/^\[([^\]]+)\]$/);
    if (head) {
      const m = head[1].match(/^tokigami\.([A-Za-z0-9_-]+)$/);
      current = m ? { login: m[1] } : null;
      if (current) people.push(current);
      continue;
    }
    if (!current) continue;
    const kv = line.match(/^([a-z_]+(?:\.[a-z0-9_]+)?)\s*=\s*"((?:[^"\\]|\\.)*)"\s*(?:#.*)?$/);
    if (!kv) {
      problems.push(`contributors/people.toml:${i + 1}: not a plain "key = \\"value\\"" line`);
      continue;
    }
    const value = JSON.parse(`"${kv[2]}"`);
    if (kv[1].startsWith('links.')) {
      if (!/^https:\/\/[^\s"<>]+$/.test(value)) problems.push(`contributors/people.toml:${i + 1}: ${kv[1]} is not an https address`);
      (current.links ||= []).push({ kind: kv[1].slice(6), url: value });
    } else current[kv[1]] = value;
  }
  for (const p of people) {
    if (!p.name) problems.push(`contributors/people.toml: [tokigami.${p.login}] has no name`);
    p.consented = Boolean(p.consent_source && p.consent_source.trim());
  }
  return { people, problems };
}

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

// How a link's kind is said on the page. Another kind is shown as written.
const LABELS = {
  website: 'website', github: 'GitHub', youtube: 'YouTube', instagram: 'Instagram', tiktok: 'TikTok',
  mastodon: 'Mastodon', bluesky: 'Bluesky', x: 'X', linkedin: 'LinkedIn',
};

// The list as HTML for the page, and the names left out for want of consent.
export function peopleList(repo, { showPending = false } = {}) {
  const { people, problems } = readPeople(repo);
  const shown = people.filter((p) => p.consented || showPending);
  const waiting = people.filter((p) => !p.consented).map((p) => p.name);
  const items = shown.map((p) => {
    const role = p.role ? `<span class="tg-role">, ${esc(p.role)}</span>` : '';
    const mark = p.consented ? '' : ` <strong class="${PENDING_MARK}">waiting for consent: not public yet</strong>`;
    const links = (p.links || []).map(({ kind, url }) => {
      const label = LABELS[kind] || kind;
      return `<li><a class="tg-link" href="${esc(url)}" aria-label="${esc(`${label}, ${p.name}`)}">${esc(label)}</a></li>`;
    });
    const row = links.length ? `\n    <ul class="tg-links">${links.join('')}</ul>` : '';
    return `  <li><span class="tg-name">${esc(p.name)}</span>${role}${mark}${row}</li>`;
  });
  const html = `<ul class="tg-people">\n${items.join('\n')}\n</ul>`;
  return { html, waiting, problems };
}
