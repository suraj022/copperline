// The window's own title bar: moving, minimizing, maximizing and closing.
'use strict';

const appWindow = window.__TAURI__.window.getCurrentWindow();

async function showMaximized() {
  const max = await appWindow.isMaximized();
  $('#maxbutton').classList.toggle('max-on', max);
  $('#maxbutton').title = max ? 'Restore' : 'Maximize';
}

$('#winbuttons').addEventListener('click', async e => {
  const b = e.target.closest('[data-win]');
  // Closing goes through the same unsaved-changes question as before.
  if (b) await appWindow[b.dataset.win]();
});

// Dragging an empty part of the bar moves the window; a double click maximizes it.
$('#titlebar').addEventListener('mousedown', e => {
  if (e.button !== 0 || e.target.closest('button')) return;
  e.preventDefault();
  if (e.detail === 2) appWindow.toggleMaximize();
  else appWindow.startDragging();
});

// The version, left of the settings button, marked when a newer one is out.
const release = { current: '', latest: '', newer: false };

function showVersion() {
  const b = $('#version');
  b.textContent = release.newer ? `v${release.current} · Update to ${release.latest}` : `v${release.current}`;
  b.classList.toggle('update', release.newer);
  b.title = release.newer ? `Version ${release.latest} is out. Click to open the download page.` : `You have version ${release.current}. Click to check for a newer one.`;
}

// `asked` is a click on the version: only then is the answer spoken.
async function checkForUpdate(asked) {
  try { Object.assign(release, await invoke('latest_release')); }
  catch (e) { if (asked) toast(String(e), true); return; }
  showVersion();
  if (asked && !release.newer) toast('You have the latest version.');
}

$('#version').addEventListener('click', () => (release.newer ? invoke('open_releases').catch(e => toast(String(e), true)) : checkForUpdate(true)));

window.addEventListener('resize', showMaximized);
showMaximized();
