export const invoke = window.__TAURI_INTERNALS__.invoke;

export function element(tag, className, ...children) {
  const el = document.createElement(tag);
  el.className = className;
  el.append(...children);
  return el;
}

const SYMBOLS = { ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓', Comma: '<', Period: '>', Equal: '=', Minus: '-', BracketLeft: '[', BracketRight: ']' };

/** "Ctrl+Alt+KeyL" as people read it: "Ctrl+Alt+L". */
export const keyName = (key) =>
  key.replace(/Arrow\w+|Comma|Period|Equal|Minus|Bracket\w+/, (code) => SYMBOLS[code]).replace(/\b(Key|Digit)(?=\w$)/, '').replace('Numpad', '숫자패드 ').replace('Super', 'Win');

/** Only the bundled logos are local paths. */
export const isBuiltIn = (site) => site.icon.startsWith('/');

/** First letter of the name, covered by the site's own icon once that loads. */
export function logo(site) {
  const letter = element('b', '', [...site.name][0].toUpperCase());
  const box = element('span', 'logo', letter);
  box.setAttribute('aria-hidden', 'true');
  const icon = new Image();
  // Bundled logos have their own shape; the rest get rounded like app icons.
  if (!isBuiltIn(site)) icon.className = 'site';
  icon.onload = () => letter.replaceWith(icon);
  icon.src = site.icon || new URL('/favicon.ico', site.url).href;
  return box;
}
