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

window.addEventListener('resize', showMaximized);
showMaximized();
