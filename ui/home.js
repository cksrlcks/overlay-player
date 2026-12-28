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

// Without a network there is simply nothing to offer.
const update = await invoke('check_update').catch(() => null);
if (update) {
  const dialog = document.querySelector('dialog');
  const [open, later, install] = ['#update', '#later', '#install'].map((id) => document.querySelector(id));
  dialog.querySelector('h2').textContent = `새 버전 ${update.version}`;
  dialog.querySelector('.notes').textContent = update.notes;
  open.hidden = false;
  open.onclick = () => dialog.showModal();
  later.onclick = () => dialog.close();
  // Asked once per run; after that the button in the header stays.
  dialog.onclose = () => sessionStorage.setItem('later', '1');
  install.onclick = async () => {
    const error = dialog.querySelector('[role="alert"]');
    error.textContent = '';
    later.disabled = install.disabled = true;
    install.textContent = '업데이트 중…';
    try {
      await invoke('install_update');
    } catch (e) {
      error.textContent = String(e);
      later.disabled = install.disabled = false;
      install.textContent = '다시 시도';
    }
  };
  if (!sessionStorage.getItem('later')) dialog.showModal();
}
