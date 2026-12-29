import { element, invoke, isBuiltIn, logo } from './shared.js';

const form = document.querySelector('form');
const error = document.querySelector('[role="alert"]');
const list = document.querySelector('#site-list');

function removeButton(site) {
  const remove = element('button', 'button', '삭제');
  remove.setAttribute('aria-label', `${site.name} 삭제`);
  remove.onclick = () => {
    if (remove.dataset.sure) return run('remove_site', { url: site.url });
    remove.dataset.sure = '1';
    remove.textContent = '정말 삭제';
    remove.setAttribute('aria-label', `${site.name} 정말 삭제`);
  };
  return remove;
}

function grip(site) {
  const el = element('button', 'grip', '⠿');
  el.setAttribute('aria-label', `${site.name} 순서 바꾸기 (위아래 화살표 키)`);
  const row = () => el.closest('li');
  const middle = (li) => li.getBoundingClientRect().top + li.offsetHeight / 2;
  // The neighbours move, never the dragged row: re-inserting it would drop the pointer capture.
  const up = () => row().previousElementSibling && row().after(row().previousElementSibling);
  const down = () => row().nextElementSibling && row().before(row().nextElementSibling);

  el.onpointerdown = (event) => {
    if (event.button) return;
    el.setPointerCapture(event.pointerId);
    row().classList.add('dragging');
  };
  el.onpointermove = ({ clientY }) => {
    if (!row().classList.contains('dragging')) return;
    while (row().previousElementSibling && clientY < middle(row().previousElementSibling)) up();
    while (row().nextElementSibling && clientY > middle(row().nextElementSibling)) down();
  };
  el.onlostpointercapture = () => {
    row().classList.remove('dragging');
    saveOrder();
  };
  el.onkeydown = (event) => {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    event.key === 'ArrowUp' ? up() : down();
    saveOrder();
  };
  return el;
}

function row(site) {
  const detail = [site.url, site.next && `다음 화: ${site.next}`, site.skip && `건너뛰기: ${site.skip}`];
  const text = element('span', 'text', site.name, element('small', '', detail.filter(Boolean).join(' · ')));
  const li = element('li', 'row', grip(site), logo(site), text, isBuiltIn(site) ? element('span', 'badge', '기본') : removeButton(site));
  li.dataset.url = site.url;
  return li;
}

async function run(command, args) {
  error.textContent = '';
  try {
    list.replaceChildren(...(await invoke(command, args)).map(row));
    return true;
  } catch (e) {
    error.textContent = String(e);
    return false;
  }
}

async function saveOrder() {
  try {
    await invoke('order_sites', { urls: [...list.children].map((li) => li.dataset.url) });
  } catch (e) {
    await run('sites');
    error.textContent = String(e);
  }
}

form.onsubmit = async (event) => {
  event.preventDefault();
  if (await run('add_site', { site: Object.fromEntries(new FormData(form)) })) form.reset();
};
// Also the cancel button.
form.onreset = () => (location.hash = 'sites');

const autoNext = document.querySelector('#auto-next');
autoNext.onchange = async () => {
  error.textContent = '';
  try {
    await invoke('set_auto_next', { on: autoNext.checked });
  } catch (e) {
    autoNext.checked = !autoNext.checked;
    error.textContent = String(e);
  }
};
autoNext.checked = await invoke('auto_next');

await run('sites');

function show() {
  const adding = location.hash === '#add';
  const tab = location.hash === '#keys' ? 'keys' : 'sites';
  error.textContent = '';
  for (const section of document.querySelectorAll('[data-tab]')) section.hidden = section.dataset.tab !== tab;
  for (const link of document.querySelectorAll('nav a')) link.setAttribute('aria-current', link.hash === `#${tab}`);
  form.hidden = !adding;
  document.querySelector('#add').hidden = adding;
  if (adding) form.elements.name.focus();
}
window.addEventListener('hashchange', show);
show();
