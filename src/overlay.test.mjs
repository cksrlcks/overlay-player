// node --test src/overlay.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

function load(labels, { iframe = false, video = false, host = 'example.com' } = {}) {
  const clicked = [];
  const els = labels.map((t) => ({ textContent: t, getAttribute: () => null, click: () => clicked.push(t) }));
  const window = new EventTarget();
  window.top = iframe ? {} : window;
  const document = { adoptedStyleSheets: [], querySelector: (css) => (video && css === 'video' ? new EventTarget() : null), querySelectorAll: () => els };
  vm.runInNewContext(readFileSync(new URL('./overlay.js', import.meta.url), 'utf8'), {
    window,
    setTimeout: (f) => f(),
    CSSStyleSheet: class { replaceSync() {} },
    Event,
    MouseEvent: Event,
    document,
    location: { hostname: host },
  });
  return { overlay: window.__overlay, clicked, window, document };
}

test('skip and next press only their own button', async () => {
  const { overlay, clicked } = load(['10초 건너뛰기', '다음', '오프닝 건너뛰기', '다음 화']);
  await overlay.skip();
  await overlay.next();
  assert.deepEqual(clicked, ['오프닝 건너뛰기', '다음 화']);
});

test('nothing is pressed when there is no matching button', async () => {
  const { overlay, clicked } = load(['광고 건너뛰기', '다음']);
  await overlay.skip();
  await overlay.next();
  assert.deepEqual(clicked, []);
});

test('loader goes away when the page is left and pin styles stay', () => {
  const { overlay, window, document } = load([]);
  overlay.pin(true);
  const pinned = [...document.adoptedStyleSheets];
  overlay.loading();
  assert.equal(document.adoptedStyleSheets.length, 2);
  window.dispatchEvent(new Event('pagehide'));
  assert.deepEqual([...document.adoptedStyleSheets], pinned);
});

test('pin turns the YouTube fullscreen on and off, never the wrong way', () => {
  const { overlay, document } = load([]);
  let shown = true;
  const button = { getClientRects: () => (shown ? [{}] : []), click: () => (document.fullscreenElement = {}) };
  document.exitFullscreen = () => (document.fullscreenElement = null);
  document.querySelector = (css) => (css.includes('.ytp-fullscreen-button') ? button : null);
  const after = (on) => (overlay.pin(on), !!document.fullscreenElement);
  assert.deepEqual([after(true), after(true), after(false), after(false)], [true, true, false, false]);
  shown = false;
  assert.equal(after(true), false);
});

test('custom text replaces the built-in pattern and prefers an exact match', async () => {
  const { overlay, clicked } = load(['다음 화', '다음편 예고', '다음편']);
  await overlay.next('다음 편');
  await overlay.next('없는 문구');
  assert.deepEqual(clicked, ['다음편']);
});

test('an iframe presses only when it plays video', async () => {
  const ad = load(['다음 화'], { iframe: true });
  const player = load(['다음 화'], { iframe: true, video: true });
  await ad.overlay.next('');
  await player.overlay.next('');
  assert.deepEqual([ad.clicked, player.clicked], [[], ['다음 화']]);
});

test('play toggles only the largest video', () => {
  const { overlay, document } = load([]);
  const video = (size, paused) => ({ clientWidth: size, clientHeight: size, paused, play() { this.paused = false; }, pause() { this.paused = true; } });
  const [preview, player] = [video(10, true), video(100, false)];
  document.querySelectorAll = () => [preview, player];
  overlay.play();
  assert.deepEqual([preview.paused, player.paused], [true, true]);
  overlay.play();
  assert.deepEqual([preview.paused, player.paused], [true, false]);
  document.querySelectorAll = () => [];
  overlay.play();
});

test('seek moves the player, but on Netflix presses its own button', async () => {
  const { overlay, document } = load([]);
  const video = { clientWidth: 1, clientHeight: 1, currentTime: 30 };
  document.querySelectorAll = () => [video];
  overlay.seek(-10);
  assert.equal(video.currentTime, 20);

  const netflix = load([], { host: 'www.netflix.com' });
  const pressed = [];
  netflix.document.querySelectorAll = () => [video];
  netflix.document.querySelector = (css) => (css === 'video' ? null : { click: () => pressed.push(css) });
  await netflix.overlay.seek(10);
  assert.deepEqual([video.currentTime, pressed], [20, ['[data-uia="control-forward10"]']]);
});

test('a partly matching button is pressed only next to a video', async () => {
  const page = load(['다음편 예고']);
  const player = load(['다음편 ▶'], { video: true });
  await page.overlay.next('다음편');
  await player.overlay.next('다음편');
  assert.deepEqual([page.clicked, player.clicked], [[], ['다음편 ▶']]);
});
