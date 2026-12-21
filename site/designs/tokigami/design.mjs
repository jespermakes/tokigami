// The one design of tokigami.org (17 Dec 2026): the look of the editor's own load screen,
// the sheet a film opens in. Grey-blue dark, the seal's red the only colour, TOKIGAMI spaced out,
// mono for names, a plain sans for reading. Replaces the earlier desktop-bar look.
// Why each part: our design notes on the site design, 17 Dec 2026.
export default {
  name: 'tokigami',
  css: ['./designs/tokigami/theme.css'],
  components: {
    Header: './designs/tokigami/Header.astro',
    Hero: './designs/tokigami/Hero.astro',
    PageTitle: './designs/tokigami/PageTitle.astro',
  },
  codeTheme: 'github-dark-dimmed',
};
