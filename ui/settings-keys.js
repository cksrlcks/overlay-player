import { element, invoke, keyName } from './shared.js';

const error = document.querySelector('[role="alert"]');
const list = document.querySelector('#key-list');
let capturing = null;

function chip(action, { key, active }) {
  const el = element('button', 'chip', keyName(key), element('span', '', active ? '✕' : '사용 불가 ✕'));
  el.setAttribute('aria-label', `${action.label} ${keyName(key)} 삭제`);
  if (!active) {
    el.classList.add('off');
    el.title = '다른 프로그램이 이미 쓰는 키입니다.';
  }
  el.onclick = () => run('remove_key', { key });
  return el;
}

function row(action) {
  const add = element('button', 'button', '키 추가');
  add.setAttribute('aria-label', `${action.label} 키 추가`);
  add.onclick = async () => {
    await stop();
    error.textContent = '';
    // Connected keys would be swallowed before this page sees them.
    await invoke('pause_keys', { on: true });
    capturing = { action: action.action, button: add };
    add.textContent = '키를 누르세요 (Esc 취소)';
    add.classList.add('primary');
  };
  return element('li', 'row key', element('span', 'text', action.label), element('span', 'chips', ...action.keys.map((k) => chip(action, k))), add);
}

async function run(command, args) {
  error.textContent = '';
  try {
    list.replaceChildren(...(await invoke(command, args)).map(row));
  } catch (e) {
    error.textContent = String(e);
    error.scrollIntoView({ block: 'nearest' });
  }
}

function release() {
  const { action, button } = capturing;
  capturing = null;
  button.textContent = '키 추가';
  button.classList.remove('primary');
  return action;
}

async function stop() {
  if (!capturing) return;
  release();
  await invoke('pause_keys', { on: false });
}

window.addEventListener('keydown', (event) => {
  if (!capturing) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.repeat || /^(Control|Alt|Shift|Meta)/.test(event.code)) return;
  if (event.code === 'Escape') return stop();
  const mods = [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Super'];
  run('add_key', { action: release(), key: [...mods.filter(Boolean), event.code].join('+') });
}, true);
window.addEventListener('blur', stop);
window.addEventListener('hashchange', stop);

run('keys');
