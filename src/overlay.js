// Injected into every page and iframe. Rust calls window.__overlay.{pin,loading,play,seek,next,ad,skip,autoNext}.
(() => {
  // Known buttons first; the label patterns cover sites (or redesigns) the selectors miss.
  const BUTTONS = {
    next: {
      css: '[data-uia="next-episode-seamless-button"], [data-uia="control-next"], [data-cy="playback-control-next-episode"], [data-testid="up-next-play-button"], .ytp-next-button',
      label: /다음\s*(화|회|에피소드)|next episode/i,
    },
    skip: {
      css: '[data-uia="player-skip-intro"], [data-uia="player-skip-recap"], .skip__button',
      label: /(오프닝|인트로|줄거리|지난 이야기).*건너뛰기|^\s*건너뛰기\s*$|skip (intro|opening|recap)/i,
    },
  };

  // Hidden in a narrow window, but it still works. YouTube also keeps the usual player's next button in this page.
  const NEXT_SHORT = { css: '#navigation-button-down button', label: /(?!)/ };
  // Asked every time: YouTube moves between its pages without loading them.
  const onShorts = () => location.hostname.endsWith('youtube.com') && location.pathname.startsWith('/shorts/');

  const plain = (s) => (s ?? '').replace(/\s+/g, '').toLowerCase();

  // Disney+ keeps its buttons inside shadow roots, which querySelectorAll does not enter.
  const all = (root, css) => [...root.querySelectorAll(css), ...[...root.querySelectorAll('*')].flatMap((el) => (el.shadowRoot ? all(el.shadowRoot, css) : []))];

  // `text` is what the user typed for this site; it replaces the built-in rules.
  const find = ({ css, label }, text) => {
    const els = all(document, 'button, [role="button"], a');
    if (text) {
      const want = plain(text);
      const named = (test) => els.find((el) => [el.getAttribute('aria-label'), el.textContent].some((s) => test(plain(s))));
      // Around an iframe player the page may only say something similar ("next episode preview"), so there it must match exactly.
      return named((s) => s === want) ?? (document.querySelector('video') ? named((s) => s.includes(want)) : undefined);
    }
    return document.querySelector(css) ?? els.find((el) => el.matches?.(css)) ?? els.find((el) => label.test(el.getAttribute('aria-label') || el.textContent));
  };

  // Players only render their controls after mouse movement.
  const wake = (video) => {
    for (const type of ['pointermove', 'mousemove'])
      video?.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: 50, clientY: 50 }));
  };

  const press = async (button, text) => {
    // Every iframe gets the command; only the ones that play video may act, not ads or comments.
    if (window !== window.top && !document.querySelector('video')) return;
    wake(document.querySelector('video'));
    for (let i = 0; i < 10; i++) {
      const el = find(button, text);
      if (el) return el.click();
      await new Promise((r) => setTimeout(r, 100));
    }
  };

  // Center of the ad's skip button. YouTube ignores clicks made by a script, so main.rs presses it with the mouse.
  // It is in the page from the start, but hidden until the ad may be skipped.
  const ad = () => {
    const box = document.querySelector('.ytp-skip-ad-button, .btn_skip[data-role="skipBtn"]')?.getBoundingClientRect();
    return box?.width ? [box.x + box.width / 2, box.y + box.height / 2] : null;
  };

  // Pages also hold small preview videos; the player is the largest one.
  const player = (css = 'video') => {
    const area = (v) => v.clientWidth * v.clientHeight;
    return [...document.querySelectorAll(css)].sort((a, b) => area(b) - area(a))[0];
  };

  // Disney+'s <video> restarts its clock at 0 on every load, so only its player knows the real position.
  const disney = () => {
    const el = document.querySelector('disney-web-player');
    return el?.mediaPlayer && el;
  };

  const play = () => {
    // Netflix keeps its own play state: paused behind its back, its player no longer resumes.
    if (location.hostname.endsWith('netflix.com'))
      return press({ css: '[data-uia="control-play-pause-play"], [data-uia="control-play-pause-pause"]', label: /(?!)/ });
    const video = player();
    const target = disney()?.mediaPlayer ?? video;
    if (video?.paused) target.play();
    else target?.pause();
  };

  const seek = (seconds) => {
    // Netflix stops with an error when the position is set directly; its own buttons move 10 seconds.
    if (location.hostname.endsWith('netflix.com'))
      return press({ css: `[data-uia="control-${seconds < 0 ? 'back' : 'forward'}10"]`, label: /(?!)/ });
    const el = disney();
    if (el) return el.mediaPlayer.seek(Math.max(0, el.getPlayheadPositionMs() + seconds * 1000));
    const video = player();
    if (video) video.currentTime += seconds;
  };

  // Pinning turns on the player's own fullscreen, which main.rs keeps inside the window.
  // These styles stretch YouTube's and Chzzk's players over the page until then, or when it cannot.
  // Chzzk swaps its player for an ad player and back, and its fullscreen button is gone meanwhile, so their shared parent is stretched; a transform above it would trap `fixed`.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    ::-webkit-scrollbar { display: none; }
    body { overflow: hidden !important; }
    #movie_player { position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; z-index: 2147483647 !important; background: #000; }
    #movie_player video { inset: 0 !important; width: 100vw !important; height: 100vh !important; object-fit: contain !important; }
    #masthead-container { display: none !important; }
    #shorts-player { position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; z-index: 2147483647 !important; background: #000; }
    #shorts-player video { inset: 0 !important; width: 100vw !important; height: 100vh !important; object-fit: contain !important; }
    /* Any of these on an element around the player holds it inside the list, and YouTube does not always use the same element. */
    :has(#shorts-player) { contain: none !important; content-visibility: visible !important; container-type: normal !important; will-change: auto !important; transform: none !important; translate: none !important; scale: none !important; rotate: none !important; perspective: none !important; filter: none !important; backdrop-filter: none !important; }
    /* YouTube names these for view transitions, which traps the player's z-index below the title and the video list. */
    :has(#movie_player) { view-transition-name: none !important; }
    :has(> #live_player_layout, > #player_layout, > [id$="AdPlayerWrapper"]) { position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; max-width: none !important; max-height: none !important; z-index: 2147483647 !important; background: #000; }
    :has(#live_player_layout, #player_layout, [id$="AdPlayerWrapper"]) { transform: none !important; }
    #preAdVideoContainer { width: 100% !important; height: 100% !important; }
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

  const FULLSCREEN = /full[\s-]?screen|전체\s*화면/i;

  // The one nearest to the video, as a page can hold more players. Sites name it in the label, class or data attributes.
  const fullscreenButton = (video) => {
    const named = (el) => [el.textContent, ...el.getAttributeNames().map((name) => el.getAttribute(name))].some((s) => FULLSCREEN.test(s));
    for (let box = video.parentElement; box; box = box.parentElement) {
      const button = all(box, 'button, [role="button"]').find((el) => el.getClientRects().length && named(el));
      if (button) return button;
    }
  };

  let pinned = false;

  const enterFullscreen = async () => {
    for (let i = 0; i < 10 && pinned && !document.fullscreenElement; i++) {
      const video = player('video, iframe[allowfullscreen], iframe[allow*="fullscreen"]');
      // A hidden player has no size; YouTube keeps one around on its other pages.
      if (video?.clientWidth) {
        // Browsers refuse the button inside an iframe without a real click, but this page may enlarge the iframe itself.
        if (video.tagName === 'IFRAME') return video.requestFullscreen().catch(() => {});
        wake(video);
        const button = fullscreenButton(video);
        if (button) return button.click();
        // The browser's own controls are not in the page.
        if (video.controls) return video.requestFullscreen().catch(() => {});
      }
      await new Promise((r) => setTimeout(r, 100));
    }
  };

  const next = (text) => (onShorts() ? press(NEXT_SHORT) : press(BUTTONS.next, text));

  // Shorts loop without an 'ended' event; the end shows only as a jump from the last second to the start of the same one.
  let autoNext = false;
  let last = {};
  document.addEventListener('timeupdate', ({ target: { currentTime, duration } }) => {
    if (!onShorts()) return;
    const now = { path: location.pathname, currentTime, duration };
    const looped = last.path === now.path && last.duration === duration && last.currentTime > duration - 1 && currentTime < Math.min(1, duration / 2);
    last = now;
    if (looped && autoNext) next();
  }, true);

  window.__overlay = {
    pin(on) {
      pinned = on;
      apply(sheet, on);
      if (on) enterFullscreen();
      // Not the button: pressed on a page that was still loading, it would turn fullscreen on once more.
      else if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
      window.dispatchEvent(new Event('resize'));
    },
    loading() {
      apply(loader, true);
      // Going back can restore this page as it was left, loader included.
      window.addEventListener('pagehide', () => apply(loader, false), { once: true });
    },
    play,
    seek,
    next,
    ad,
    skip: (text) => (ad() ? undefined : press(BUTTONS.skip, text)),
    autoNext: (on) => (autoNext = on),
  };
})();
