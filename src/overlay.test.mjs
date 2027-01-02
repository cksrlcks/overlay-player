// node --test src/overlay.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

function load(labels, { iframe = false, video = false, host = 'example.com', path = '/' } = {}) {
  const clicked = [];
  const els = labels.map((t) => ({ textContent: t, getAttribute: () => null, click: () => clicked.push(t) }));
  const window = new EventTarget();
  window.top = iframe ? {} : window;
  const document = Object.assign(new EventTarget(), { adoptedStyleSheets: [], querySelector: (css) => (video && css === 'video' ? new EventTarget() : null), querySelectorAll: () => els });
  const location = { hostname: host, pathname: path };
  vm.runInNewContext(readFileSync(new URL('./overlay.js', import.meta.url), 'utf8'), {
    window,
    setTimeout: (f) => f(),
    CSSStyleSheet: class { replaceSync() {} },
    Event,
    MouseEvent: Event,
    document,
    location,
  });
  return { overlay: window.__overlay, clicked, window, document, location };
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

test("an ad's skip button is left to the mouse, and only once it is shown", async () => {
  const { overlay, document, clicked } = load(['건너뛰기']);
  let width = 0;
  document.querySelector = (css) => (css.includes('.ytp-skip-ad-button') && css.includes('.btn_skip') ? { getBoundingClientRect: () => ({ x: 100, y: 50, width, height: 20 }) } : null);
  assert.equal(overlay.ad(), null);
  width = 40;
  assert.deepEqual([...overlay.ad()], [120, 60]);
  await overlay.skip();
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

test('pin presses the visible fullscreen button nearest to the largest video, and unpin leaves fullscreen', () => {
  const { overlay, document } = load([]);
  const pressed = [];
  const button = (name, attributes, shown = true) => ({
    textContent: '',
    getAttributeNames: () => Object.keys(attributes),
    getAttribute: (key) => attributes[key],
    getClientRects: () => (shown ? [{}] : []),
    click: () => (pressed.push(name), (document.fullscreenElement = {})),
  });
  document.exitFullscreen = async () => (document.fullscreenElement = null);
  const video = (size, buttons, page) => ({ clientWidth: size, clientHeight: size, dispatchEvent() {}, parentElement: { querySelectorAll: () => buttons, parentElement: { querySelectorAll: () => page } } });
  const other = button('other player', { class: 'fullscreen' });
  const small = video(10, [other], [other]);
  const pin = (...videos) => {
    document.querySelectorAll = () => videos;
    overlay.pin(true);
    overlay.pin(true);
    overlay.pin(false);
    assert.ok(!document.fullscreenElement);
    return pressed.splice(0);
  };
  const buttons = [button('volume', { 'aria-label': '음소거' }), button('hidden', { class: 'fullscreen' }, false), button('player', { 'data-uia': 'control-fullscreen-enter' })];
  assert.deepEqual(pin(small, video(100, buttons, [other])), ['player']);
  assert.deepEqual(pin(video(100, [button('korean', { title: '전체 화면' })], [])), ['korean']);
  assert.deepEqual(pin(video(100, [], [])), []);
  assert.deepEqual(pin(video(0, buttons, [])), []);
  const frame = { ...video(200, [], []), tagName: 'IFRAME', requestFullscreen: async () => (pressed.push('iframe'), (document.fullscreenElement = {})) };
  assert.deepEqual(pin(video(100, buttons, []), frame), ['iframe']);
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

test('play on Netflix presses its own button and never touches the video', async () => {
  const { overlay, document } = load([], { host: 'www.netflix.com' });
  const video = { clientWidth: 1, clientHeight: 1, paused: true, play: () => assert.fail(), pause: () => assert.fail() };
  const pressed = [];
  document.querySelectorAll = () => [video];
  document.querySelector = (css) => (css === 'video' ? null : { click: () => pressed.push(css) });
  await overlay.play();
  assert.equal(pressed.length, 1);
  assert.match(pressed[0], /control-play-pause-play.*control-play-pause-pause/);
});

test('a partly matching button is pressed only next to a video', async () => {
  const page = load(['다음편 예고']);
  const player = load(['다음편 ▶'], { video: true });
  await page.overlay.next('다음편');
  await player.overlay.next('다음편');
  assert.deepEqual([page.clicked, player.clicked], [[], ['다음편 ▶']]);
});

test('a Short moves on when it loops, and only then', () => {
  const { overlay, document, location } = load([], { host: 'www.youtube.com', path: '/shorts/a' });
  const pressed = [];
  document.querySelector = (css) => (css === 'video' ? null : { click: () => pressed.push(css) });
  const play = (duration, ...times) => {
    for (const currentTime of times)
      document.dispatchEvent(Object.defineProperty(new Event('timeupdate'), 'target', { value: { currentTime, duration } }));
    return pressed.splice(0).length;
  };
  assert.equal(play(30, 29.8, 0.1), 0); // off until told
  overlay.autoNext(true);
  assert.equal(play(30, 15, 29.8, 0.1, 0.3), 1);
  assert.equal(play(30, 15, 0.1), 0); // rewound by hand
  play(30, 29.8);
  location.pathname = '/shorts/b';
  assert.equal(play(30, 0), 0); // swiped to another one at the last moment
  play(30, 29.8);
  assert.equal(play(20, 0), 0);
  location.pathname = '/watch';
  assert.equal(play(30, 29.8, 0.1), 0);
  overlay.next();
  location.pathname = '/shorts/b';
  overlay.next();
  assert.deepEqual(pressed.map((css) => css.includes('navigation-button-down')), [false, true]);
});

test("Disney+ is moved and paused through its own player, not the video's clock", () => {
  const { overlay, document } = load([], { host: 'www.disneyplus.com' });
  const calls = [];
  const video = { clientWidth: 1, clientHeight: 1, currentTime: 3, paused: false };
  const mediaPlayer = { seek: (ms) => calls.push(ms), play: () => calls.push('play'), pause: () => calls.push('pause') };
  let position = 600_000;
  document.querySelectorAll = () => [video];
  document.querySelector = (css) => (css === 'disney-web-player' ? { mediaPlayer, getPlayheadPositionMs: () => position } : null);
  overlay.seek(10);
  position = 4_000;
  overlay.seek(-10);
  overlay.play();
  video.paused = true;
  overlay.play();
  assert.deepEqual(calls, [610_000, 0, 'pause', 'play']);
  assert.equal(video.currentTime, 3);
});

test('buttons inside shadow roots are found', async () => {
  const { overlay, document } = load([]);
  const pressed = [];
  const button = { textContent: '다음 화', getAttribute: () => null, click: () => pressed.push('next') };
  const inner = { querySelectorAll: (css) => (css === '*' ? [] : [button]) };
  const outer = { querySelectorAll: (css) => (css === '*' ? [{ shadowRoot: inner }] : []) };
  document.querySelectorAll = (css) => (css === '*' ? [{ shadowRoot: outer }] : []);
  await overlay.next();
  assert.deepEqual(pressed, ['next']);
});
