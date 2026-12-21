// Refuses a build that is not fit to deploy. Runs after `astro build`; exit 1 stops deploy.sh.
//
// - every page of the map exists (the app links to the fixed ones: crates/engine/src/hyprcut_site.rs)
// - the search index was built
// - no em-dash, no private path, and FilmCraft/ArtCraft only in the credit line
// - every internal link points at a page that exists
// - every <title> and og:title is "<page topic> | Tokigami, the video editor for Omarchy" (home: the name alone); every page has its own description
// - links to our GitHub go only to the public repos: jespermakes/tokigami, tokigami-vocut,
//   tokigami-roughcut. The private old names (jespermakes/vocut, roughcut, hyprcut) and any other
//   jespermakes repo stop the build; so does a local address (localhost, a private IP, a
//   bare host name with no domain, a file share) outside a code example
// - /install carries the install line exactly as the README has it

import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { PENDING_MARK } from './people.mjs';

const site = join(dirname(fileURLToPath(import.meta.url)), '..');
const dist = join(site, 'dist');
const repo = process.env.TG_REPO || join(site, '..');

// The pages the app links to. Read from the app's own list, so the two never drift.
const appList = readFileSync(join(repo, 'crates/engine/src/hyprcut_site.rs'), 'utf8');
// Every site path in it: the `path:` of each page and the constants a page names (FEEDBACK).
const fixed = [...new Set([...appList.matchAll(/"(\/[a-z0-9\/-]*)"/g)].map((m) => m[1]))];
// The rest of the map: pages the site promises in its navigation.
const map = ['/feedback', '/install', '/faq', '/about', '/philosophy', '/roadmap', '/contribute'];
const required = [...new Set([...fixed, ...map])];

const problems = [];
const PUBLIC_REPOS = ['tokigami', 'tokigami-vocut', 'tokigami-roughcut'];
const LOCAL = new RegExp(
  [
    'localhost',
    '\\b127\\.\\d+\\.\\d+\\.\\d+',
    '\\b10\\.\\d+\\.\\d+\\.\\d+\\b',
    '\\b192\\.168\\.\\d+\\.\\d+',
    '\\b172\\.(?:1[6-9]|2\\d|3[01])\\.\\d+\\.\\d+',
    '\\bhttps?://[a-z][\\w-]*(?::\\d+)?(?=[/"\'\\s<]|$)',
    '\\b(?:sftp|smb|file)://',
  ].join('|'),
  'i',
);
// The install line, exactly as the editor's README has it (packaging/tokigami/README.md).
const readme = readFileSync(join(repo, 'packaging/tokigami/README.md'), 'utf8');
const installLine = (readme.match(/^curl -fsSLO https:\/\/(?:raw\.githubusercontent\.com\/\S+|github\.com\/\S+\/releases\/latest\/download\/)install\.sh$/m) || [])[0];
if (!installLine) problems.push('packaging/tokigami/README.md has no curl install line to check /install against');
const NAME = 'Tokigami, the video editor for Omarchy';
const DEFAULT_DESC = readFileSync(join(site, 'astro.config.mjs'), 'utf8').match(/description: '([^']*)'/)[1];
// A page's text without tags (code blocks are split into coloured spans).
const plain = (h) => h.replace(/<[^>]*>/g, '').replaceAll('&amp;', '&').replaceAll('&#x2F;', '/').replaceAll('&quot;', '"');
const page = (url) => join(dist, url === '/' ? '' : url, 'index.html');

if (fixed.length < 11) problems.push(`read only ${fixed.length} fixed pages from hyprcut_site.rs; expected 11`);
const pagesTable = appList.slice(appList.indexOf('pub const PAGES'), appList.indexOf('];', appList.indexOf('pub const PAGES')));
if (/"https:\/\//.test(pagesTable)) {
  problems.push('hyprcut_site.rs links off the site: a link the app opens must be a tokigami.org page');
}
for (const url of required) if (!existsSync(page(url))) problems.push(`missing page ${url}`);
if (!existsSync(join(dist, '404.html'))) problems.push('missing 404.html');
if (installLine && existsSync(page('/install')) && !plain(readFileSync(page('/install'), 'utf8')).includes(installLine)) {
  problems.push(`/install does not carry the README's install line: ${installLine}`);
}
if (!existsSync(join(dist, 'pagefind/pagefind.js'))) problems.push('missing search index (dist/pagefind)');

function html(dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) return n === 'pagefind' || n === '_astro' ? [] : html(p);
    return n.endsWith('.html') ? [p] : [];
  });
}

const CREDIT = 'built on FilmCraft, MIT/Apache';
const files = html(dist);
for (const f of files) {
  const rel = relative(dist, f);
  const text = readFileSync(f, 'utf8');
  if (text.includes('—')) problems.push(`${rel}: has an em-dash`);
  if (/\/mnt\/[A-Za-z]/.test(text)) problems.push(`${rel}: shows a drive path`);
  // Our public repos only. The add-ons were private as jespermakes/vocut and roughcut.
  for (const m of text.matchAll(/github(?:usercontent)?\.com\/jespermakes\/([A-Za-z0-9_.-]+)/g)) {
    if (!PUBLIC_REPOS.includes(m[1])) problems.push(`${rel}: links jespermakes/${m[1]}, not one of the public repos (${PUBLIC_REPOS.join(', ')})`);
  }
  // A code example may name a local address (the bridge on 127.0.0.1); its copy button holds it too.
  const prose = text.replace(/<(pre|code|script|style)\b[\s\S]*?<\/\1>/g, ' ').replace(/data-code="[^"]*"/g, ' ');
  // Generic on purpose: loopback, private IP ranges, a host name with no dot (http://name or
  // name:port in a link), and file-share addresses.
  if (LOCAL.test(prose)) problems.push(`${rel}: links or names a local address`);
  if (/\/home\/[a-z]/.test(text)) problems.push(`${rel}: shows a home folder path`);
  // Search: every title says what Tokigami is (src/routeData.ts writes it), and every
  // page carries its own description, not the site's default.
  const head = text.slice(0, text.indexOf('</head>'));
  const title = (head.match(/<title>([^<]*)<\/title>/) || [])[1] || '';
  const og = (head.match(/<meta property="og:title" content="([^"]*)"/) || [])[1] || '';
  const desc = (head.match(/<meta name="description" content="([^"]*)"/) || [])[1] || '';
  // The home page is the name alone; every other page leads with its own topic.
  const want = rel === 'index.html' ? new RegExp(`^${NAME}$`) : new RegExp(`^\\S.* \\| ${NAME}$`);
  if (!want.test(title)) problems.push(`${rel}: <title> "${title}" is not "<page topic> | ${NAME}"`);
  if (!want.test(og)) problems.push(`${rel}: og:title "${og}" is not "<page topic> | ${NAME}"`);
  if (rel !== '404.html' && (!desc || desc === DEFAULT_DESC)) problems.push(`${rel}: has no description of its own`);
  // About may credit the base in its own words; elsewhere only the footer line names it.
  // Code (a binary or package name in a command) is a fact, not a name shown off: skipped.
  const named = text
    .replaceAll(CREDIT, '')
    .replace(/<(pre|code|script|style)\b[\s\S]*?<\/\1>/g, ' ')
    .replace(/<meta[^>]*>/g, ' ');
  if (rel !== 'about/index.html' && /filmcraft|artcraft/i.test(named.replace(/<[^>]*>/g, ' '))) {
    problems.push(`${rel}: names FilmCraft or ArtCraft outside the credit line`);
  }
  for (const m of text.matchAll(/(?:href|src)="(\/[^"#?]*)/g)) {
    const url = m[1];
    if (url.startsWith('//') || url.startsWith('/_astro/') || url.startsWith('/pagefind/')) continue;
    const target = join(dist, url);
    const ok =
      (existsSync(target) && statSync(target).isFile()) ||
      existsSync(join(target, 'index.html')) ||
      existsSync(target + '.html');
    if (!ok) problems.push(`${rel}: link or image ${url} goes nowhere`);
  }
}

// A person's links on /people (people.mjs) are https only, as their own pages are.
for (const f of files) for (const m of readFileSync(f, 'utf8').matchAll(/<a class="tg-link" href="([^"]*)"/g)) if (!m[1].startsWith('https://')) problems.push(`${relative(dist, f)}: a person's link is not https: ${m[1]}`);
// A person who has not said yes yet (people.mjs) never goes up, even in a preview build's dist.
for (const f of files) if (readFileSync(f, 'utf8').includes(PENDING_MARK)) problems.push(`${relative(dist, f)}: lists someone waiting for consent (contributors/people.toml)`);

const unique = [...new Set(problems)];
if (unique.length) {
  console.error(`check: ${unique.length} problem(s), not fit to deploy`);
  for (const p of unique) console.error(`  ${p}`);
  process.exit(1);
}
console.log(`check: ${files.length} pages, all ${required.length} map pages present, search index built`);
