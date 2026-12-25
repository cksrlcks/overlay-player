// node --test src/overlay.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

function load(labels) {
  const clicked = [];
  const els = labels.map((t) => ({ textContent: t, getAttribute: () => null, click: () => clicked.push(t) }));
  const window = {};
  vm.runInNewContext(readFileSync(new URL('./overlay.js', import.meta.url), 'utf8'), {
    window,
    setTimeout: (f) => f(),
    CSSStyleSheet: class { replaceSync() {} },
    document: { querySelector: () => null, querySelectorAll: () => els },
  });
  return { overlay: window.__overlay, clicked };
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
