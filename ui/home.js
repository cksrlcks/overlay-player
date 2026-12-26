import { element, invoke, keyName, logo } from './shared.js';

const add = document.querySelector('.add');
for (const site of await invoke('sites')) {
  const tile = element('a', 'tile', element('span', 'art', logo(site)), element('span', 'name', site.name));
  tile.href = site.url;
  add.before(tile);
}

for (const { label, keys } of await invoke('keys')) {
  const names = keys.filter((k) => k.active).flatMap(({ key }) => [element('kbd', '', keyName(key)), ' ']);
  if (names.length) document.querySelector('.keys').append(element('li', '', ...names, label));
}

for (const button of document.querySelectorAll('[data-settings]'))
  button.onclick = () => invoke('open_settings', { tab: button.dataset.settings });

document.querySelector('.tiles').onclick = (event) => {
  if (event.target.closest('.tile:not(.add)')) window.__overlay.loading();
};
