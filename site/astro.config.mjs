// tokigami.org: the frame. Content comes from docs/manual and docs/site (see CONTENT.md),
// copied into src/content/docs by scripts/assemble.mjs before every build.
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { fileURLToPath } from 'node:url';

// The design: designs/<TG_DESIGN>/ (design.mjs, Home.astro, theme.css, any component overrides).
// The words never change with it: every design builds the same docs/ pages.
const DESIGN = process.env.TG_DESIGN || 'tokigami';
const design = (await import(`./designs/${DESIGN}/design.mjs`)).default;

export default defineConfig({
  site: 'https://tokigami.org',
  trailingSlash: 'never',
  build: { format: 'directory' },
  // No image service: nothing to optimise yet, and the build stays plain.
  image: { service: { entrypoint: 'astro/assets/services/noop' } },
  vite: { resolve: { alias: { '@design': fileURLToPath(new URL(`./designs/${DESIGN}`, import.meta.url)) } } },
  integrations: [
    starlight({
      title: 'tokigami',
      description: 'a video editor for Omarchy, made by Jesper Makes.',
      logo: { src: './src/assets/mark.svg', alt: 'Tokigami' },
      favicon: '/favicon.png',
      customCss: design.css,
      routeMiddleware: './src/routeData.ts',
      head: [{ tag: 'script', attrs: { src: '/video.js', defer: true } }],
      lastUpdated: false,
      editLink: undefined,
      credits: false,
      disable404Route: true,
      tableOfContents: { minHeadingLevel: 2, maxHeadingLevel: 3 },
      expressiveCode: {
        themes: [design.codeTheme || 'github-dark-dimmed'],
        styleOverrides: { borderRadius: '0', codeFontFamily: 'var(--sl-font-mono)', uiFontFamily: 'var(--sl-font)' },
      },
      components: {
        Footer: './src/components/Footer.astro',
        ThemeSelect: './src/components/Empty.astro',
        ...design.components,
      },
      sidebar: [
        {
          label: 'Start here',
          items: [
            { label: 'Home', link: '/' },
            { slug: 'install' },
            { slug: 'faq' },
            { slug: 'feedback' },
          ],
        },
        { label: 'Manual', items: [{ autogenerate: { directory: 'manual' } }] },
        {
          label: 'Cut with your agent',
          items: [
            { slug: 'agents' },
            { slug: 'vo-cut' },
            { slug: 'rough-cut' },
            { slug: 'film-format' },
          ],
        },
        { label: 'Learn', items: [{ slug: 'tips' }, { slug: 'videos' }] },
        {
          label: 'The project',
          items: [
            { slug: 'about' },
            { slug: 'people' },
            { slug: 'philosophy' },
            { slug: 'roadmap' },
            { slug: 'contribute' },
          ],
        },
      ],
    }),
  ],
});
