export const invoke = window.__TAURI_INTERNALS__.invoke;

export function element(tag, className, ...children) {
  const el = document.createElement(tag);
  el.className = className;
  el.append(...children);
  return el;
}

/** First letter of the name, covered by the site's own icon once that loads. */
export function logo(site) {
  const letter = element('b', '', [...site.name][0].toUpperCase());
  const box = element('span', 'logo', letter);
  box.setAttribute('aria-hidden', 'true');
  const icon = new Image();
  icon.className = 'site';
  icon.onload = () => letter.replaceWith(icon);
  icon.src = site.icon || new URL('/favicon.ico', site.url).href;
  return box;
}
