// Injected into every page and iframe. Rust calls window.__overlay.{pin,loading,play,seek,next,skip}.
(() => {
  // Known buttons first; the label patterns cover sites (or redesigns) the selectors miss.
  const BUTTONS = {
    next: {
      css: '[data-uia="next-episode-seamless-button"], [data-uia="control-next"], [data-cy="playback-control-next-episode"], .ytp-next-button',
      label: /다음\s*(화|회|에피소드)|next episode/i,
    },
    skip: {
      css: '[data-uia="player-skip-intro"], [data-uia="player-skip-recap"]',
      label: /(오프닝|인트로|줄거리|지난 이야기).*건너뛰기|^\s*건너뛰기\s*$|skip (intro|opening|recap)/i,
    },
  };

  const plain = (s) => (s ?? '').replace(/\s+/g, '').toLowerCase();

  // `text` is what the user typed for this site; it replaces the built-in rules.
  const find = ({ css, label }, text) => {
    const els = [...document.querySelectorAll('button, [role="button"], a')];
    if (text) {
      const want = plain(text);
      const named = (test) => els.find((el) => [el.getAttribute('aria-label'), el.textContent].some((s) => test(plain(s))));
      // Around an iframe player the page may only say something similar ("next episode preview"), so there it must match exactly.
      return named((s) => s === want) ?? (document.querySelector('video') ? named((s) => s.includes(want)) : undefined);
    }
    return document.querySelector(css) ?? els.find((el) => label.test(el.getAttribute('aria-label') || el.textContent));
  };

  const press = async (button, text) => {
    // Every iframe gets the command; only the ones that play video may act, not ads or comments.
    if (window !== window.top && !document.querySelector('video')) return;
    // Players only render their controls after mouse movement.
    const target = document.querySelector('video');
    for (const type of ['pointermove', 'mousemove'])
      target?.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: 50, clientY: 50 }));
    for (let i = 0; i < 10; i++) {
      const el = find(button, text);
      if (el) return el.click();
      await new Promise((r) => setTimeout(r, 100));
    }
  };

  // Pages also hold small preview videos; the player is the largest one.
  const player = () => {
    const area = (v) => v.clientWidth * v.clientHeight;
    return [...document.querySelectorAll('video')].sort((a, b) => area(b) - area(a))[0];
  };

  const play = () => {
    const video = player();
    if (video?.paused) video.play();
    else video?.pause();
  };

  const seek = (seconds) => {
    // Netflix stops with an error when the position is set directly; its own buttons move 10 seconds.
    if (location.hostname.endsWith('netflix.com'))
      return press({ css: `[data-uia="control-${seconds < 0 ? 'back' : 'forward'}10"]`, label: /(?!)/ });
    const video = player();
    if (video) video.currentTime += seconds;
  };

  // Netflix's player already fills the window. YouTube's goes fullscreen, which main.rs keeps inside the window;
  // these styles stretch it over the page until then, or when it cannot.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    ::-webkit-scrollbar { display: none; }
    body { overflow: hidden !important; }
    #movie_player { position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; z-index: 2147483647 !important; background: #000; }
    #movie_player video { inset: 0 !important; width: 100vw !important; height: 100vh !important; object-fit: contain !important; }
    #masthead-container { display: none !important; }
    /* YouTube names these for view transitions, which traps the player's z-index below the title and the video list. */
    :has(#movie_player) { view-transition-name: none !important; }
  `);

  // The old page stays up until the next site answers; dim it and spin so the click visibly registered.
  const loader = new CSSStyleSheet();
  loader.replaceSync(`
    html::before, html::after { content: '' !important; display: block !important; position: fixed !important; z-index: 2147483647 !important; pointer-events: none !important; box-sizing: border-box !important; }
    html::before { inset: 0 !important; background: rgb(0 0 0 / .7) !important; }
    html::after { top: calc(50vh - 24px) !important; left: calc(50vw - 24px) !important; width: 48px !important; height: 48px !important; border: 4px solid rgb(255 255 255 / .25) !important; border-top-color: #fff !important; border-radius: 50% !important; animation: __overlay-spin .8s linear infinite !important; }
    @keyframes __overlay-spin { to { transform: rotate(1turn); } }
  `);

  const apply = (style, on) => {
    const rest = document.adoptedStyleSheets.filter((s) => s !== style);
    document.adoptedStyleSheets = on ? [...rest, style] : rest;
  };

  const fullscreen = (on) => {
    const button = document.querySelector('#movie_player .ytp-fullscreen-button');
    // YouTube keeps the last player around, hidden, on its other pages.
    if (!button?.getClientRects().length) return;
    if (on && !document.fullscreenElement) button.click();
    // Not the button: pressed on a page that was still loading, it would turn fullscreen on once more.
    if (!on && document.fullscreenElement) document.exitFullscreen();
  };

  window.__overlay = {
    pin(on) {
      apply(sheet, on);
      fullscreen(on);
      window.dispatchEvent(new Event('resize'));
    },
    loading() {
      apply(loader, true);
      // Going back can restore this page as it was left, loader included.
      window.addEventListener('pagehide', () => apply(loader, false), { once: true });
    },
    play,
    seek,
    next: (text) => press(BUTTONS.next, text),
    skip: (text) => press(BUTTONS.skip, text),
  };
})();
