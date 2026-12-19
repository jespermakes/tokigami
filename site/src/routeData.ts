// Every page's <title> and og:title say what Tokigami is: the video editor for Omarchy. The page's own heading is untouched; only the head changes.
// check.mjs refuses a page whose title lacks NAME.
import { defineRouteMiddleware } from '@astrojs/starlight/route-data';

export const NAME = 'Tokigami, the video editor for Omarchy';

export const onRequest = defineRouteMiddleware((context) => {
  const route = context.locals.starlightRoute;
  const home = context.url.pathname === '/' || context.url.pathname === '';
  const title = home ? NAME : `${route.entry.data.title} | ${NAME}`;
  for (const tag of route.head) {
    if (tag.tag === 'title') tag.content = title;
    if (tag.tag === 'meta' && tag.attrs?.property === 'og:title') tag.attrs.content = title;
    if (tag.tag === 'meta' && tag.attrs?.property === 'og:site_name') tag.attrs.content = NAME;
  }
});
