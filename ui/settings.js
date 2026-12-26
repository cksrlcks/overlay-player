import { element, invoke, logo } from './shared.js';

const form = document.querySelector('form');
const error = document.querySelector('[role="alert"]');
const list = document.querySelector('#site-list');

function row(site) {
  const detail = [site.url, site.next && `다음 화: ${site.next}`, site.skip && `건너뛰기: ${site.skip}`];
  const remove = element('button', 'button', '삭제');
  remove.setAttribute('aria-label', `${site.name} 삭제`);
  remove.onclick = () => {
    if (remove.dataset.sure) return run('remove_site', { url: site.url });
    remove.dataset.sure = '1';
    remove.textContent = '정말 삭제';
    remove.setAttribute('aria-label', `${site.name} 정말 삭제`);
  };
  const text = element('span', 'text', site.name, element('small', '', detail.filter(Boolean).join(' · ')));
  return element('li', 'row', logo(site), text, remove);
}

async function run(command, args) {
  error.textContent = '';
  try {
    const sites = await invoke(command, args);
    const empty = element('li', 'row', element('small', '', '아직 추가한 사이트가 없습니다.'));
    list.replaceChildren(...(sites.length ? sites.map(row) : [empty]));
    return true;
  } catch (e) {
    error.textContent = String(e);
    return false;
  }
}

form.onsubmit = async (event) => {
  event.preventDefault();
  if (await run('add_site', { site: Object.fromEntries(new FormData(form)) })) form.reset();
};

await run('sites');

function show() {
  const tab = location.hash === '#keys' ? 'keys' : 'sites';
  error.textContent = '';
  for (const section of document.querySelectorAll('[data-tab]')) section.hidden = section.dataset.tab !== tab;
  for (const link of document.querySelectorAll('.tabs a')) link.setAttribute('aria-current', link.hash === `#${tab}`);
  if (tab === 'sites') form.elements.name.focus();
}
window.addEventListener('hashchange', show);
show();
