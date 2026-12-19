// Refuses a build that is not fit to deploy. Runs after `astro build`; exit 1 stops deploy.sh.
//
// - every page of the map exists (the app links to the fixed ones: crates/engine/src/hyprcut_site.rs)
// - the search index was built
// - no em-dash, no private path, and FilmCraft/ArtCraft only in the credit line
// - every internal link points at a page that exists
// - every <title> and og:title is "<page topic> | Tokigami, the video editor for Omarchy" (home: the name alone); every page has its own description
// - no link to the tokigami repository while it is not public (the app's report row goes to /feedback)

import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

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
const NAME = 'Tokigami, the video editor for Omarchy';
const DEFAULT_DESC = readFileSync(join(site, 'astro.config.mjs'), 'utf8').match(/description: '([^']*)'/)[1];
const page = (url) => join(dist, url === '/' ? '' : url, 'index.html');

if (fixed.length < 10) problems.push(`read only ${fixed.length} fixed pages from hyprcut_site.rs; expected 10`);
const pagesTable = appList.slice(appList.indexOf('pub const PAGES'), appList.indexOf('];', appList.indexOf('pub const PAGES')));
if (/"https:\/\//.test(pagesTable)) {
  problems.push('hyprcut_site.rs links off the site: a link the app opens must be a tokigami.org page');
}
for (const url of required) if (!existsSync(page(url))) problems.push(`missing page ${url}`);
if (!existsSync(join(dist, '404.html'))) problems.push('missing 404.html');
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
  // The public repository does not answer yet (404): no page may send a reader there.
  if (/github\.com\/jespermakes\/tokigami/.test(text)) problems.push(`${rel}: links the tokigami repository, which is not public yet`);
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

const unique = [...new Set(problems)];
if (unique.length) {
  console.error(`check: ${unique.length} problem(s), not fit to deploy`);
  for (const p of unique) console.error(`  ${p}`);
  process.exit(1);
}
console.log(`check: ${files.length} pages, all ${required.length} map pages present, search index built`);
