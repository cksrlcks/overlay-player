import { element, invoke, logo } from './shared.js';

const add = document.querySelector('.add');
for (const site of await invoke('sites')) {
  const tile = element('a', 'tile', element('span', 'art', logo(site)), element('span', 'name', site.name));
  tile.href = site.url;
  add.before(tile);
}

document.querySelector('.tiles').onclick = (event) => {
  if (event.target.closest('.tile:not(.add)')) window.__overlay.loading();
};
