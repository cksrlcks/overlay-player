// node --test src/overlay.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

function load(labels, { iframe = false, video = false } = {}) {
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

test('a partly matching button is pressed only next to a video', async () => {
  const page = load(['다음편 예고']);
  const player = load(['다음편 ▶'], { video: true });
  await page.overlay.next('다음편');
  await player.overlay.next('다음편');
  assert.deepEqual([page.clicked, player.clicked], [[], ['다음편 ▶']]);
});
