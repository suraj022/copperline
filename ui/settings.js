// The settings page: the choices the original keeps under its Options menu
// (User interface, Set, Directories, Backup). Each takes effect as it is made.
// The Rust core keeps and checks them; S.prefs is the window's copy.
'use strict';

const SETTING_PAGES = [['mouse', 'Mouse and touchpad'], ['look', 'Appearance'], ['edit', 'Editing and routing'],
  ['new', 'New designs'], ['backup', 'Backup'], ['folders', 'Folders']];
// What “Restore defaults” puts back on each page.
const SETTING_KEYS = {
  mouse: ['wheelStep', 'wheelReverse', 'pinchSpeed'],
  look: ['boardBackground', 'schematicBackground', 'gridShow', 'gridStyle', 'gridSpacing', 'cursor', 'checkUpdates'],
  edit: ['reach', 'snapPads', 'snapLength', 'optimizeReach', 'moveMode', 'obstacles', 'loops', 'routeBend', 'wireBend', 'bends', 'liveDrc'],
  new: ['schGrid', 'brdGrid', 'boardWidth', 'boardHeight', 'trackWidth', 'viaDrill'],
  backup: ['backups', 'autoSave'],
  folders: [],
};
const settings = { page: 'mouse', view: {} };

// Copies choices into the window's working state; `keys` says which changed.
function applyPrefs(keys) {
  const p = S.prefs, has = k => !keys || keys.includes(k);
  for (const k of ['moveMode', 'obstacles', 'loops']) if (has(k)) S.opts[k] = p[k];
  if (has('routeBend') || has('bends')) S.routeBend = p.bends.includes(p.routeBend) ? p.routeBend : p.bends[0];
  if (has('wireBend') || has('bends')) S.bend = p.bends.includes(p.wireBend) ? p.wireBend : p.bends[0];
  if (has('trackWidth')) S.opts.width = p.trackWidth;
  if (has('viaDrill')) S.opts.drill = p.viaDrill;
  painter.gridMin = p.gridSpacing;
  painter.gridDots = p.gridStyle === 'dots';
  painter.stamp++;
  if (has('autoSave')) scheduleAutosave();
  renderChrome();
  draw();
}

async function loadPrefs() {
  settings.view = await call('prefs');
  S.prefs = settings.view.prefs;
  applyPrefs();
}

async function setPrefs(change) {
  try {
    settings.view = await call('set_prefs', change);
  } catch (e) { toast(String(e), true); return; }
  S.prefs = settings.view.prefs;
  applyPrefs(change.reset || Object.keys(change.prefs));
}

// The safety copies the original makes every few minutes of unsaved work.
let autosaver = 0;
function scheduleAutosave() {
  clearInterval(autosaver);
  if (S.prefs.autoSave > 0) autosaver = setInterval(() => call('autosave').catch(e => toast(String(e), true)), S.prefs.autoSave * 60000);
}

// ---------- the page ----------

const row = (label, control, note = '') => `<div class="setting"><div><b>${label}</b>${note ? `<span class="muted">${note}</span>` : ''}</div><div>${control}</div></div>`;
const choose = (attr, value, list) => `<select ${attr}>${list.map(([v, l]) => `<option value="${v}" ${String(v) === String(value) ? 'selected' : ''}>${l}</option>`).join('')}</select>`;
const pick = (key, list) => choose(`data-pref="${key}"`, S.prefs[key], list);
const tick = (key, label) => `<label class="tick"><input type="checkbox" data-pref="${key}" ${S.prefs[key] ? 'checked' : ''}> ${label}</label>`;
const amount = (key, label) => `<input data-pref="${key}" data-kind="length" value="${shownLength(S.prefs[key])}" aria-label="${label}"><span class="muted unit">${S.units || 'mm'}</span>`;
const SLIDERS = {
  wheelStep: [0, 40, 1, v => (+v ? `${v}% a notch` : 'Off')],
  pinchSpeed: [0.5, 5, 0.25, v => `${v}×`],
  reach: [3, 30, 1, v => `${v} px`],
  gridSpacing: [4, 40, 1, v => `${v} px`],
};
function slider(key) {
  const [low, high, step, shown] = SLIDERS[key];
  return `<input type="range" data-pref="${key}" min="${low}" max="${high}" step="${step}" value="${S.prefs[key]}"><output data-for="${key}">${shown(S.prefs[key])}</output>`;
}

const BACKGROUNDS = [['theme', 'Same as the window'], ['dark', 'Dark'], ['light', 'Light']];

const SETTING_HTML = {
  mouse: () => row('Wheel zoom', slider('wheelStep'), 'How much one notch of the wheel zooms. All the way left turns it off.')
    + row('Wheel direction', tick('wheelReverse', 'Reverse it'))
    + row('Pinch zoom', slider('pinchSpeed'), 'How fast two fingers zoom on a touchpad.'),

  look: () => row('Window colours', choose('data-own="theme"', document.documentElement.dataset.theme, [['dark', 'Dark'], ['light', 'Light']]))
    + row('Board background', pick('boardBackground', BACKGROUNDS))
    + row('Schematic background', pick('schematicBackground', BACKGROUNDS))
    + row('Units', choose('data-own="units"', S.units || 'mm', [['mm', 'Millimetres'], ['mil', 'Mils'], ['inch', 'Inches']]), 'Files are saved the same way whatever you pick.')
    + row('Grid', tick('gridShow', 'Show the grid') + pick('gridStyle', [['lines', 'Lines'], ['dots', 'Dots']]))
    + row('Closest grid on screen', slider('gridSpacing'), 'When grid lines would be closer than this, every other one is left out.')
    + row('Pointer', pick('cursor', [['small', 'Small cross'], ['large', 'Cross over the whole drawing']]))
    + row('Pad and track names', `<label class="tick"><input type="checkbox" data-own="names" ${painter.showNames ? 'checked' : ''}> Show them on the board</label>`)
    + row('Updates', tick('checkUpdates', 'Look for a newer version at start'), 'Asks GitHub for the number of the latest release. Nothing about you or your designs is sent.'),

  edit: () => row('Click reach', slider('reach'), 'How near the pointer must be to pick something.')
    + row('Snap when routing', tick('snapPads', 'Take hold of pads, vias and trace ends'), 'Holding Alt lets go for the moment.')
    + row('Snap distance', amount('snapLength', 'Snap distance'), 'How far off a signal a route may be started.')
    + row('Optimize reach', amount('optimizeReach', 'Optimize reach'), 'The Optimize button makes one of trace or net pieces this close together or out of line. 0 joins only what is already straight.')
    + row('Live DRC', tick('liveDrc', 'Check the board after every change and while routing'), 'Errors are hatched on the board as they appear.')
    + row('Dragging traces', pick('moveMode', [['keep', 'Keep angles'], ['free', 'Stretch freely'], ['off', 'Disconnect']]))
    + row('Obstacles when routing', pick('obstacles', [['walk', 'Walk around'], ['ignore', 'Ignore']]))
    + row('Remove old trace', pick('loops', [['yes', 'Yes'], ['no', 'No']]), 'When a new route replaces an old one.')
    + row('Bend when routing', pick('routeBend', S.prefs.bends.map(n => [n, BENDS[n]])))
    + row('Bend for lines and nets', pick('wireBend', S.prefs.bends.map(n => [n, BENDS[n]])))
    + row('Right-click cycles through', [1, 4, 0, 2, 3].map(n => `<label class="tick"><input type="checkbox" data-bend="${n}" ${S.prefs.bends.includes(n) ? 'checked' : ''}> ${BENDS[n]}</label>`).join('')),

  new: () => '<p class="muted">Used for designs you make from now on. Designs you open keep their own.</p>'
    + row('Schematic grid', amount('schGrid', 'Schematic grid'))
    + row('Board grid', amount('brdGrid', 'Board grid'))
    + row('Board width', amount('boardWidth', 'Board width'))
    + row('Board height', amount('boardHeight', 'Board height'))
    + row('Track width', amount('trackWidth', 'Track width'), 'Also what routing starts with. Changing the width while routing changes this.')
    + row('Via drill', amount('viaDrill', 'Via drill')),

  backup: () => row('Earlier copies kept', pick('backups', [0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map(n => [n, n || 'None'])), 'Each save keeps the file it replaces, as name.s#1 (newest) to name.s#9, and .b# for boards.')
    + row('Safety copy of unsaved work', pick('autoSave', [0, 1, 2, 5, 10, 15, 30, 60].map(n => [n, n ? `Every ${n} minute${n > 1 ? 's' : ''}` : 'Never'])), 'Written beside a design that has been saved before, as name.s## and name.b##.'),

  folders: () => {
    const list = (kind, folders) => folders.map(f => `<div class="folder"><span title="${esc(f)}">${esc(f)}</span><button class="btn" data-drop="${kind}" data-path="${esc(f)}">Remove</button></div>`).join('') || '<div class="muted">None added.</div>';
    const v = settings.view;
    return '<h3>Part libraries</h3>' + list('libraries', v.libraryFolders)
      + '<button class="btn" data-add="libraries">Add a folder…</button>'
      + (v.otherFolders.length ? `<p class="muted">Always searched: ${v.otherFolders.map(esc).join(' · ')}</p>` : '')
      + '<h3>Projects shown on the start page</h3>' + list('projects', v.projectFolders)
      + '<button class="btn" data-add="projects">Add a folder…</button>';
  },
};

function settingsDialog(page) {
  if (typeof page === 'string') settings.page = page;
  const keepScroll = $('#setpage')?.scrollTop || 0;
  modal(`<h2>Settings</h2><div class="settings">
    <nav>${SETTING_PAGES.map(([k, l]) => `<button data-page="${k}" class="${k === settings.page ? 'on' : ''}">${l}</button>`).join('')}
      <span class="spacer"></span><button data-shortcuts>Keyboard shortcuts…</button></nav>
    <div id="setpage">${SETTING_HTML[settings.page]()}</div></div>
    <div class="buttons">${SETTING_KEYS[settings.page].length ? '<button class="btn" data-restore>Restore this page’s defaults</button>' : ''}<span class="spacer"></span><button class="btn primary" data-act="close">Done</button></div>`, true);
  $('#setpage').scrollTop = keepScroll;
  const card = $('#modalcard');
  card.oninput = e => {
    const key = e.target.dataset.pref;
    if (e.target.type === 'range') card.querySelector(`output[data-for="${key}"]`).textContent = SLIDERS[key][3](e.target.value);
  };
  card.onchange = async e => {
    const t = e.target, d = t.dataset;
    if (d.own === 'theme') setTheme(t.value, true);
    else if (d.own === 'units') setUnits(t.value);
    else if (d.own === 'names') { painter.showNames = t.checked; keep('names', t.checked); painter.stamp++; draw(); }
    else if (d.bend !== undefined) {
      const bends = [1, 4, 0, 2, 3].filter(n => card.querySelector(`[data-bend="${n}"]`).checked);
      if (bends.length) await setPrefs({ prefs: { bends } });
    } else if (d.pref) {
      let value = t.type === 'checkbox' ? t.checked : t.value;
      if (d.kind === 'length') value = typedLength(t.value);
      else if (t.type === 'range' || ['routeBend', 'wireBend', 'backups', 'autoSave'].includes(d.pref)) value = +value;
      if (!Number.isNaN(value)) await setPrefs({ prefs: { [d.pref]: value } });
    } else return;
    // Shown again, so that a value out of range reads as what was kept.
    if ($('#setpage')) settingsDialog();
  };
  card.onclick = async e => {
    const b = e.target.closest('button');
    if (!b) return;
    const d = b.dataset;
    if (d.page) { $('#setpage').scrollTop = 0; settingsDialog(d.page); return; }
    if (d.shortcuts !== undefined) { keysDialog(); return; }
    if (d.restore !== undefined) await setPrefs({ reset: SETTING_KEYS[settings.page] });
    else if (d.add) {
      const path = await invoke('pick_path', { kind: 'folder', name: '' });
      if (!path) return;
      settings.view = await call('add_folder', { path, kind: d.add });
    } else if (d.drop) settings.view = await call('remove_folder', { path: d.path, kind: d.drop });
    else return;
    settingsDialog();
  };
}

actions.settings = () => settingsDialog();

// A cross over the whole drawing, for those who had the original's large one.
const paintUnderCross = overlay.paint;
overlay.paint = function (ctx, p) {
  paintUnderCross.call(this, ctx, p);
  if (S.prefs.cursor !== 'large' || !S.px) return;
  const s = p.size(), [x0, y1] = p.toWorld(0, 0), [x1, y0] = p.toWorld(s.w, s.h);
  ctx.save();
  ctx.strokeStyle = getComputedStyle(p.canvas).getPropertyValue('--muted').trim();
  ctx.lineWidth = 1 / p.view.k;
  ctx.globalAlpha = 0.7;
  ctx.beginPath();
  ctx.moveTo(x0, S.snap[1]); ctx.lineTo(x1, S.snap[1]);
  ctx.moveTo(S.snap[0], y0); ctx.lineTo(S.snap[0], y1);
  ctx.stroke();
  ctx.restore();
};
