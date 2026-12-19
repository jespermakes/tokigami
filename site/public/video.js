// Click-to-load video: a linked poster whose href is a youtube-nocookie.com embed becomes the
// player only when clicked. Nothing loads from YouTube before that. Without this script the
// link still works: it opens the video.
document.addEventListener('click', (e) => {
  const a = e.target.closest('a[href^="https://www.youtube-nocookie.com/embed/"]');
  if (!a || !a.querySelector('img') || e.ctrlKey || e.metaKey || e.shiftKey) return;
  e.preventDefault();
  const f = document.createElement('iframe');
  f.src = a.href;
  f.title = a.querySelector('img').alt || 'Video';
  f.allow = 'autoplay; encrypted-media; picture-in-picture; fullscreen';
  f.allowFullscreen = true;
  f.referrerPolicy = 'strict-origin-when-cross-origin';
  f.className = 'tg-video';
  a.replaceWith(f);
  f.focus();
});
