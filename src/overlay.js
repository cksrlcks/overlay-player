// Injected into every page. Rust calls window.__overlay.{pin,next,skip}.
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

  const find = ({ css, label }) =>
    document.querySelector(css) ??
    [...document.querySelectorAll('button, [role="button"], a')].find((el) =>
      label.test(el.getAttribute('aria-label') || el.textContent),
    );

  const press = async (button) => {
    // Players only render their controls after mouse movement.
    const target = document.querySelector('video');
    for (const type of ['pointermove', 'mousemove'])
      target?.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: 50, clientY: 50 }));
    for (let i = 0; i < 10; i++) {
      const el = find(button);
      if (el) return el.click();
      await new Promise((r) => setTimeout(r, 100));
    }
  };

  // Netflix's player already fills the window; YouTube's has to be stretched over the page.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    ::-webkit-scrollbar { display: none; }
    body { overflow: hidden !important; }
    #movie_player { position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; z-index: 2147483647 !important; background: #000; }
    #movie_player video { inset: 0 !important; width: 100vw !important; height: 100vh !important; object-fit: contain !important; }
    #masthead-container { display: none !important; }
  `);

  window.__overlay = {
    pin(on) {
      const rest = document.adoptedStyleSheets.filter((s) => s !== sheet);
      document.adoptedStyleSheets = on ? [...rest, sheet] : rest;
      window.dispatchEvent(new Event('resize'));
    },
    next: () => press(BUTTONS.next),
    skip: () => press(BUTTONS.skip),
  };
})();
