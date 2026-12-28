import { element, invoke, keyName, logo } from './shared.js';

const add = document.querySelector('.add');
for (const site of await invoke('sites')) {
  const tile = element('a', 'tile', element('span', 'art', logo(site)), element('span', 'name', site.name));
  tile.href = site.url;
  add.before(tile);
}

// The rest are listed in the settings.
const MAIN = ['play', 'back', 'forward', 'pin'];
for (const { action, label, keys } of await invoke('keys')) {
  // The last one is what the user added, or the default that every keyboard has.
  const shown = MAIN.includes(action) && keys.findLast((k) => k.active);
  if (shown) document.querySelector('.keys').append(element('li', '', element('kbd', '', keyName(shown.key)), ' ', label));
}

for (const button of document.querySelectorAll('[data-settings]'))
  button.onclick = () => invoke('open_settings', { tab: button.dataset.settings });

document.querySelector('.tiles').onclick = (event) => {
  if (event.target.closest('.tile:not(.add)')) window.__overlay.loading();
};
