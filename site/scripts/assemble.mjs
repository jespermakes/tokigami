// Gathers the site's pages into src/content/docs before a build (see CONTENT.md).
//
//   docs/manual/**   -> src/content/docs/manual/**   (/manual/...)
//   docs/site/*.md   -> src/content/docs/site/*.md   (/<name>, through a `slug:` line)
//   site/stubs/...   -> fills any page of the map that has no real file yet
//
// The folders keep the repo's layout, so a relative image link (`img/x.png`,
// `../manual/img/x.png`) works the same here as on GitHub. Frontmatter is kept as written;
// two lines are added: `slug:` for a project page, and `sidebar.order` from `order`.

import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { peopleList } from './people.mjs';

const site = join(dirname(fileURLToPath(import.meta.url)), '..');
const repo = process.env.TG_REPO || join(site, '..');
const out = join(site, 'src/content/docs');

const sources = [
  { from: join(repo, 'docs/manual'), to: join(out, 'manual'), stubs: join(site, 'stubs/manual'), kind: 'manual' },
  { from: join(repo, 'docs/site'), to: join(out, 'site'), stubs: join(site, 'stubs/site'), kind: 'site' },
];

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

function files(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? files(p) : [p];
  });
}

// Adds `slug` and `sidebar.order` to a page's frontmatter. Returns null if the page has none.
function frontmatter(text, { slug }) {
  const m = text.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?/);
  if (!m) return null;
  // A plain `title:` or `description:` with ": " inside is invalid YAML ("How to help: code").
  // Writers should not have to know that, so a plain one-line value is quoted here.
  const quote = (l) =>
    l.replace(/^(title|description):[ \t]+(?!["'|>])(.*\S)[ \t]*$/, (_, k, v) => `${k}: ${JSON.stringify(v)}`);
  let fm = m[1].split(/\r?\n/).map(quote).join('\n');
  const lines = fm.split(/\r?\n/);
  const order = lines.find((l) => /^order:\s*-?\d+(\.\d+)?\s*$/.test(l));
  if (order && !lines.some((l) => /^sidebar:/.test(l))) {
    fm = lines.filter((l) => l !== order).join('\n') + `\nsidebar:\n  order: ${order.split(':')[1].trim()}`;
  }
  if (slug && !lines.some((l) => /^slug:/.test(l))) fm += `\nslug: ${slug}`;
  // The page heading is the frontmatter title. A first `# Heading` in the body (there for
  // GitHub, where frontmatter is not shown) would be a second h1 on the site: dropped here.
  const body = text.slice(m[0].length).replace(/^\s*# [^\n]*\n/, '');
  return `---\n${fm}\n---\n` + body;
}

const report = { real: [], stub: [], problems: [] };

// /people: the list from contributors/people.toml where a page says <!-- people --> (people.mjs).
function people(text) {
  if (!text.includes('<!-- people -->')) return text;
  const list = peopleList(repo, { showPending: process.env.TG_SHOW_PENDING === '1' });
  report.problems.push(...list.problems);
  if (list.waiting.length) console.log(`  people: waiting for consent, ${process.env.TG_SHOW_PENDING === '1' ? 'shown marked' : 'left out'}: ${list.waiting.join(', ')}`);
  return text.replace('<!-- people -->', list.html);
}

for (const src of sources) {
  const real = new Set();
  const take = (file, base, isStub) => {
    const rel = relative(base, file);
    const dest = join(src.to, rel);
    mkdirSync(dirname(dest), { recursive: true });
    if (!/\.mdx?$/.test(file)) {
      cpSync(file, dest);
      return;
    }
    // A project page's URL is its file name at the site root: docs/site/vo-cut.md -> /vo-cut.
    // docs/site/index.md is not a page: the home page is site/src/pages/index.astro.
    if (src.kind === 'site' && rel.includes('/')) {
      report.problems.push(`docs/site/${rel}: project pages live directly in docs/site/, not in a sub-folder`);
      return;
    }
    if (src.kind === 'site' && rel === 'index.md') return;
    const name = rel.replace(/\.mdx?$/, '');
    const text = frontmatter(readFileSync(file, 'utf8'), { slug: src.kind === 'site' ? name : null });
    if (text === null) {
      report.problems.push(`${relative(repo, file)}: no frontmatter (title and description are required)`);
      return;
    }
    if (!/^title:/m.test(text.split('\n---')[0])) report.problems.push(`${relative(repo, file)}: no title`);
    writeFileSync(dest, people(text));
    (isStub ? report.stub : report.real).push(src.kind === 'site' ? `/${name}` : `/manual${name === 'index' ? '' : '/' + name.replace(/\/index$/, '')}`);
  };
  for (const f of files(src.from)) {
    real.add(relative(src.from, f));
    take(f, src.from, false);
  }
  for (const f of files(src.stubs)) {
    if (!real.has(relative(src.stubs, f))) take(f, src.stubs, true);
  }
}

console.log(`assemble: ${report.real.length} real pages, ${report.stub.length} stubs`);
if (report.stub.length) console.log(`  stubs: ${report.stub.join(' ')}`);
if (report.problems.length) {
  for (const p of report.problems) console.error(`  problem: ${p}`);
  process.exit(1);
}
