// The window: tools, panels and dialogs. All design logic lives in the Rust core.
'use strict';

const invoke = window.__TAURI__.core.invoke;
const $ = sel => document.querySelector(sel);
const esc = v => String(v ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

window.onerror = (m, src, line) => invoke('log', { message: `${m} (${src}:${line})` });
window.onunhandledrejection = e => invoke('log', { message: `unhandled: ${e.reason?.stack || e.reason}` });

const ICONS = {
  select: '<path d="M5 3l14 8-6 1.5L10 19z"/>',
  move: '<path d="M12 3v18M3 12h18M9 6l3-3 3 3M9 18l3 3 3-3M6 9l-3 3 3 3M18 9l3 3-3 3"/>',
  rotate: '<path d="M19 12a7 7 0 1 1-2.5-5.4M17 3v4h-4"/>',
  mirror: '<path d="M12 3v18" stroke-dasharray="2 3"/><path d="M9 7L4 17h5zM15 7l5 10h-5z"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/>',
  delete: '<path d="M4 7h16M10 3h4M6 7l1 13h10l1-13M10 11v6M14 11v6"/>',
  add: '<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M12 8v8M8 12h8"/>',
  net: '<path d="M4 18h6V6h10"/><circle cx="4" cy="18" r="1.8"/><circle cx="20" cy="6" r="1.8"/>',
  bus: '<path d="M4 18h6V6h10" stroke-width="4"/>',
  label: '<path d="M3 7h12l6 5-6 5H3z"/><path d="M7 12h6"/>',
  junction: '<path d="M3 12h18M12 3v18"/><circle cx="12" cy="12" r="3.5" fill="currentColor"/>',
  text: '<path d="M5 6V4h14v2M12 4v16M9 20h6"/>',
  line: '<path d="M5 19L19 5"/><circle cx="5" cy="19" r="1.5"/><circle cx="19" cy="5" r="1.5"/>',
  circle: '<circle cx="12" cy="12" r="8"/>',
  rect: '<rect x="4" y="6" width="16" height="12"/>',
  route: '<path d="M5 19v-5l9-9h5"/><circle cx="5" cy="19" r="2.2"/><circle cx="19" cy="5" r="2.2"/>',
  ripup: '<path d="M5 19L19 5" stroke-dasharray="3 3"/><path d="M5 5l5 5M10 5l-5 5"/>',
  relayer: '<path d="M4 6h16M4 18h16"/><path d="M12 8.5v7M9 12.5l3 3 3-3"/>',
  optimize: '<path d="M3 8l5 2 4-3 4 3 5-2" opacity=".45"/><path d="M3 16h18"/><circle cx="3" cy="16" r="1.6"/><circle cx="21" cy="16" r="1.6"/>',
  change: '<path d="M4 7h9M19 7h1M4 17h3M13 17h7"/><circle cx="16" cy="7" r="2.6"/><circle cx="10" cy="17" r="2.6"/>',
  unpour: '<path d="M12 3l8 6-3 10H7L4 9z" stroke-dasharray="3 3"/>',
  auto: '<path d="M13 3L5 14h6l-1 7 8-11h-6z"/>',
  view3d: '<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9"/>',
  preview: '<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="7.5" cy="9.5" r="1.3"/><circle cx="16.5" cy="14.5" r="1.3"/><path d="M9 9.5h3l3 5"/>',
  rats: '<circle cx="5" cy="18" r="2.5"/><circle cx="19" cy="18" r="2.5"/><circle cx="12" cy="5" r="2.5"/><path d="M6.5 15.5l4-8M13.5 7.5l4 8M8.5 18h7" stroke-dasharray="2 2.2"/>',
  airwires: '<circle cx="5" cy="19" r="2.5"/><circle cx="19" cy="5" r="2.5"/><path d="M7 17L17 7" stroke-dasharray="3 3"/>',
  polygon: '<path d="M12 3l8 6-3 11H7L4 9z"/>',
  hole: '<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3"/>',
  outline: '<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"/>',
  undo: '<path d="M9 7L4 12l5 5M4 12h11a5 5 0 0 1 0 10h-2"/>',
  redo: '<path d="M15 7l5 5-5 5M20 12H9a5 5 0 0 0 0 10h2"/>',
  save: '<path d="M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6"/>',
  export: '<path d="M12 4v11M8 11l4 4 4-4M5 19h14"/>',
  check: '<path d="M4 13l5 5L20 6"/>',
  open: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  chip: '<rect x="7" y="7" width="10" height="10" rx="1.5"/><path d="M10 7V3M14 7V3M10 21v-4M14 21v-4M7 10H3M7 14H3M21 10h-4M21 14h-4"/>',
  new: '<path d="M6 3h8l4 4v14H6zM14 3v4h4M12 11v6M9 14h6"/>',
  folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM12 11v5M9.5 13.5h5"/>',
  gear: '<circle cx="12" cy="12" r="3.2"/><path d="M10.4 3h3.2l.5 2.4 2 .8 2.1-1.3 2.2 2.2-1.3 2.1.8 2 2.4.5v3.2l-2.4.5-.8 2 1.3 2.1-2.2 2.2-2.1-1.3-2 .8-.5 2.4h-3.2l-.5-2.4-2-.8-2.1 1.3-2.2-2.2 1.3-2.1-.8-2-2.4-.5v-3.2l2.4-.5.8-2-1.3-2.1 2.2-2.2 2.1 1.3 2-.8z"/>',
  theme: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5L19 19M19 5l-1.5 1.5M6.5 17.5L5 19"/>',
  library: '<path d="M5 4h3v16H5zM10 4h3v16h-3zM15 5l3-1 3 15-3 1z"/>',
  arc: '<path d="M4 18a12 12 0 0 1 16-11"/><circle cx="4" cy="18" r="1.5"/><circle cx="20" cy="7" r="1.5"/>',
  split: '<path d="M3 17l9-9 9 9"/><circle cx="12" cy="8" r="2"/>',
  miter: '<path d="M5 20v-9l6-6h9"/>',
  dimension: '<path d="M4 5v14M20 5v14M4 12h16M7 9l-3 3 3 3M17 9l3 3-3 3"/>',
  frame: '<rect x="3" y="4" width="18" height="16"/><rect x="6" y="7" width="12" height="10"/>',
  smash: '<path d="M5 6h6M8 6v8M14 12h6M17 12v7M13 7l3-3"/>',
  group: '<path d="M5 8l7-4 8 5-3 10-11-2z" stroke-dasharray="3 2.5"/>',
  paste: '<path d="M9 4h6v3H9zM9 5H6v15h12V5h-3"/>',
  via: '<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3.5" fill="currentColor"/>',
  signal: '<circle cx="5" cy="17" r="2.5"/><circle cx="19" cy="7" r="2.5"/><path d="M7 16l10-8" stroke-dasharray="2 2.5"/>',
  meander: '<path d="M3 14h3V7h4v10h4V7h4v7h3"/>',
  fanout: '<rect x="8" y="8" width="8" height="8"/><path d="M8 8L4 4M16 8l4-4M8 16l-4 4M16 16l4 4"/>',
  pinswap: '<path d="M4 8h13M14 5l3 3-3 3M20 16H7M10 13l-3 3 3 3"/>',
  gateswap: '<rect x="3" y="3" width="8" height="8"/><rect x="13" y="13" width="8" height="8"/><path d="M15 6h4v4M9 18H5v-4"/>',
  show: '<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
  pin: '<path d="M4 12h12M16 6v12"/><circle cx="4" cy="12" r="2"/>',
  pad: '<rect x="5" y="5" width="14" height="14" rx="4"/><circle cx="12" cy="12" r="3"/>',
  smd: '<rect x="4" y="8" width="16" height="8" rx="1" fill="currentColor"/>',
  more: '<circle cx="5" cy="12" r="1.6" fill="currentColor"/><circle cx="12" cy="12" r="1.6" fill="currentColor"/><circle cx="19" cy="12" r="1.6" fill="currentColor"/>',
};
const icon = n => `<svg viewBox="0 0 24 24">${ICONS[n]}</svg>`;

// [name, label, key, views]
const TOOLS = [
  ['select', 'Select and drag', 'V', 'sch brd lib'], ['group', 'Select inside a drawn shape', 'G', 'sch brd lib'],
  ['move', 'Move', 'M', 'sch brd lib'], ['rotate', 'Rotate', 'R', 'sch brd lib'], ['mirror', 'Mirror', 'X', 'sch brd lib'],
  ['copy', 'Copy', 'C', 'sch brd lib'], ['paste', 'Paste (Ctrl+V)', '', 'sch brd lib'], ['delete', 'Delete', 'D', 'sch brd lib'],
  ['smash', 'Smash: move a part’s name and value on their own', '', 'sch brd'], ['show', 'Highlight a part or net', '', 'sch brd'],
  ['change', 'Change: pick a setting, then click what should have it', '', 'sch brd lib'],
  ['optimize', 'Optimize: make traces and nets into as few straight pieces as possible (the selected ones, or all)', '', 'sch brd'], null,
  ['add', 'Add a part', 'A', 'sch brd'], ['net', 'Draw a net (wire)', 'N', 'sch'],
  ['bus', 'Draw a bus', '', 'sch'], ['label', 'Label a net', 'L', 'sch'], ['junction', 'Junction dot', 'J', 'sch'],
  ['pinswap', 'Swap two pins', '', 'sch'], ['gateswap', 'Swap two gates', '', 'sch'],
  ['route', 'Route a trace', 'T', 'brd'], ['ripup', 'Rip up: one trace, connected copper or everything', 'U', 'brd'],
  ['relayer', 'Move a trace to another layer', '', 'brd'],
  ['rats', 'Ratsnest: recalculate the unrouted connections (airwires)', '', 'brd'], ['auto', 'Auto-route', '', 'brd'],
  ['via', 'Via', '', 'brd'], ['signal', 'Connect pads (board without schematic)', '', 'brd'],
  ['meander', 'Lengthen a trace (length tuning)', '', 'brd'], ['fanout', 'Fan out a surface-mounted part', '', 'brd'],
  ['polygon', 'Copper area / polygon', 'P', 'brd lib'], ['hole', 'Mounting hole', 'H', 'brd lib'],
  ['outline', 'Board size', '', 'brd'],
  ['pin', 'Pin', '', 'lib'], ['pad', 'Through-hole pad', '', 'lib'], ['smd', 'Surface pad', '', 'lib'], null,
  ['text', 'Text', '', 'sch brd lib'], ['line', 'Line', 'W', 'sch brd lib'],
  ['arc', 'Arc', '', 'sch brd lib'], ['circle', 'Circle', '', 'sch brd lib'], ['rect', 'Filled box', '', 'sch brd lib'],
  ['split', 'Add a corner to a wire', '', 'sch brd lib'], ['miter', 'Cut or round a corner', '', 'sch brd lib'],
  ['dimension', 'Dimension line', '', 'sch brd'], ['frame', 'Drawing frame', '', 'sch lib'],
];

const libKind = () => S.state.lib?.target?.[0];
function toolFits(t) {
  if (!t[3].includes(S.view)) return false;
  if (S.view !== 'lib') return t[0] !== 'signal' || !S.state.sch;
  if (['pin', 'frame'].includes(t[0])) return libKind() === 'symbols';
  if (['pad', 'smd', 'hole'].includes(t[0])) return libKind() === 'packages';
  return true;
}

const HINTS = {
  change: 'Click each thing to change it · pick another setting above or with the toolbar button',
  relayer: 'Click a trace to move it, between its pads and vias, to another layer · Shift-click moves one straight piece',
  select: 'Click to select · drag a trace or a copper-area side or corner · Shift-drag moves a whole area · right-click for more',
  group: 'Click around the things you want · double-click closes the shape',
  paste: 'Click to drop what you copied · Esc when done',
  smash: 'Click a part to free its name and value, again to put them back', show: 'Click a part or net to highlight all of it',
  pinswap: 'Click one pin, then the pin to swap it with', gateswap: 'Click one gate, then the gate to swap it with',
  via: 'Click on a trace or pad of a signal, or name the signal above', signal: 'Click the pads to join · double-click finishes',
  meander: 'Click a straight piece of trace to make the signal longer', fanout: 'Click a surface-mounted part to give its pads vias',
  arc: 'Click the start, the end, then a point the curve passes through',
  split: 'Click a wire or copper-area side, then click where the new corner goes', miter: 'Click a corner to cut it',
  dimension: 'Click two points, then where the measurement goes', frame: 'Click two opposite corners',
  pin: 'Click to place a pin · right-click turns it', pad: 'Click to place a pad', smd: 'Click to place a surface pad · right-click turns it',
  invoke: 'Click to place the gate',
  move: 'Click an object, a trace or a copper-area corner to pick it up, click again to drop it',
  rotate: 'Click an object to rotate it', mirror: 'Click an object to mirror it (on a board: flip to the other side)',
  copy: 'Click an object, then click where the copy goes', delete: 'Click an object to delete it · on a copper-area corner, only the corner goes',
  net: 'Click a pin to start · click to bend · right-click changes the bend · double-click ends',
  bus: 'Click to draw a bus · double-click ends', label: 'Click a net to show its name', junction: 'Click where net wires cross to join them',
  route: 'Click a pad to start · Enter completes · Backspace steps back · Space: via to the next layer, click to place it · right-click: move the 45° corner',
  ripup: 'Click a trace or via to turn it back into airwires', polygon: 'Click the corners · double-click closes the area · Ratsnest fills it with copper · Backspace steps back',
  hole: 'Click to place a mounting hole', text: 'Click to place text', line: 'Click to draw · double-click ends',
  circle: 'Click the centre, then the edge', rect: 'Click one corner, then the opposite one',
  add: 'Click to place · right-click rotates · middle-click mirrors · Esc when done',
};

const S = {
  state: { sch: false, brd: false, sheets: 0 },
  screen: 'home', view: 'sch', sheet: 0,
  tool: 'select', tab: 'props',
  grid: 2.54, gridByView: {},
  mouse: [0, 0], snap: [0, 0], alt: false,
  selected: new Set(), info: null,
  wire: null, route: null, carry: null, ghost: null, box: null, drag: null, pan: null, shape: null,
  bend: 0, routeBend: 1, lands: [], on: null, lastDown: null, pins: [], issues: null, airwires: 0, gone: [], copper: [1, 16],
  first: null, invoke: null,
  // The settings page's choices; see settings.js.
  prefs: { wheelStep: 10, wheelReverse: false, pinchSpeed: 2.5, boardBackground: 'theme', schematicBackground: 'theme', gridShow: true, cursor: 'small', reach: 7, snapLength: 0.508, snapPads: true, bends: [0, 1, 4, 2, 3], trackWidth: 0.1524, viaDrill: 0.3 },
  opts: {
    width: 0.1524, drill: 0.3, layer: 1, drawLayer: { sch: 97, brd: 21, symbols: 94, packages: 21 }, signal: 'GND', viaSignal: '',
    toLayer: 0, ripup: 'trace', miter: 1.27, round: false, moveMode: 'keep', obstacles: 'walk', loops: 'yes',
    pin: { name: '', length: 'middle', direction: 'io', function: 'none', visible: 'both', turn: 0 },
    pad: { name: '', drill: 0.8, diameter: 0, shape: 'round' },
    smd: { name: '', dx: 1.5, dy: 0.6, roundness: 0, layer: 1, turn: 0 },
  },
};

const painter = new Painter($('#canvas'), graphics);

function toast(msg, bad) {
  const el = document.createElement('div');
  el.className = 'toast' + (bad ? ' bad' : '');
  el.textContent = msg;
  $('#toasts').appendChild(el);
  setTimeout(() => el.remove(), bad ? 6000 : 3500);
}

const message = msg => { $('#message').textContent = msg; };

async function call(cmd, args = {}) {
  return invoke('call', { cmd, args: { view: S.view, sheet: S.sheet, hidden: hiddenLayers(), only: S.filter || [], ...args } });
}

// Lengths are kept in millimetres and shown in the chosen unit.
const UNIT_MM = { mm: 1, mil: 0.0254, inch: 25.4 };
const PLACES = { mm: 4, mil: 2, inch: 5 };
const shownLength = mm => String(+(mm / UNIT_MM[S.units || 'mm']).toFixed(PLACES[S.units || 'mm']));
// What was typed, in millimetres; a unit written after the number wins.
const typedLength = text => {
  const m = String(text).trim().match(/^(-?[\d.]+)\s*(mm|mil|inch|in)?$/i);
  if (!m) return NaN;
  const u = (m[2] || S.units || 'mm').toLowerCase();
  return +(+m[1] * UNIT_MM[u === 'in' ? 'inch' : u]).toFixed(6);
};

// Runs a change and redraws; problems show up as a message.
async function act(cmd, args = {}) {
  try {
    const r = await call(cmd, args);
    await refresh();
    return r ?? true;
  } catch (e) {
    toast(String(e), true);
    await refresh();
    return null;
  }
}

const hiddenLayers = () => [...painter.layers.values()].filter(l => !l.visible).map(l => l.n);

async function refresh(fit = false) {
  S.state = await invoke('call', { cmd: 'state', args: {} });
  if (S.view === 'sch' && S.sheet >= S.state.sheets) S.sheet = Math.max(0, S.state.sheets - 1);
  const has = !!S.state[S.view];
  if (has) {
    const sc = await call('scene');
    painter.setLayers(sc.layers);
    painter.setScene(sc.prims);
    S.anchors = sc.anchors || [];
    painter.names = sc.names || [];
    S.gone = sc.gone || [];
    if (sc.copper?.length) S.copper = sc.copper;
    S.grid = sc.grid;
    S.pins = sc.pins || [];
    S.lands = S.view === 'brd' ? await call('route_anchors').catch(() => []) : [];
    S.corners = S.view === 'brd' ? await call('pad_corners').catch(() => null) : null;
    S.airwires = sc.airwires;
  } else {
    painter.setScene([]);
    painter.names = [];
    S.pins = [];
  }
  if (fit) fitView();
  if (S.screen === 'edit' && !['add', 'invoke'].includes(S.tool)) {
    const t = TOOLS.find(x => x && x[0] === S.tool);
    if (t && !toolFits(t)) S.tool = 'select';
  }
  if (S.selected.size === 1) {
    S.info = await call('info', { id: [...S.selected][0] }).catch(() => null);
    if (!S.info) S.selected.clear();
  } else S.info = null;
  renderChrome();
  draw();
  marksChanged();
}

// ---------- layout ----------

// A library drawing is small, so never zoom in closer than a sensible area.
function fitView() {
  if (S.view !== 'lib') return painter.fit();
  const r = libKind() === 'packages' ? 5 : 12.7;
  const b = painter.bounds() || [-r, -r, r, r];
  painter.fit([Math.min(b[0], -r), Math.min(b[1], -r), Math.max(b[2], r), Math.max(b[3], r)]);
}

function renderChrome() {
  const st = S.state, editing = S.screen === 'edit', lib = S.view === 'lib';
  $('#home').classList.toggle('hidden', editing);
  $('#editor').classList.toggle('hidden', !editing);
  const open = st.sch || st.brd || st.lib;
  $('#docname').textContent = lib && editing ? (st.lib?.name ?? '') : (st.sch || st.brd ? st.name : '');
  $('#dirty').className = (lib && editing ? st.lib?.dirty : st.dirty) ? 'on' : '';
  $('#viewswitch').classList.toggle('hidden', !open);
  $('.cmd').classList.toggle('hidden', !editing);
  document.querySelectorAll('#viewswitch button').forEach(b => b.classList.toggle('on', editing && b.dataset.view === S.view));

  const act = (id, ic, title, off, text = '') =>
    `<button class="icon" data-act="${id}" title="${title}" ${off ? 'disabled' : ''}>${icon(ic)}${text ? `<span class="label">${text}</span>` : ''}</button>`;
  const stacks = lib ? st.lib : st;
  // File and history buttons live in the title bar, design tools below it.
  $('#quickfiles').innerHTML = act('new', 'new', 'New design (Ctrl+N)', false) + act('openfile', 'open', 'Open (Ctrl+O)', false);
  $('#quickedit').innerHTML = editing ? act('save', 'save', 'Save (Ctrl+S)', false)
    + act('undo', 'undo', 'Undo (Ctrl+Z)', !stacks?.undo) + act('redo', 'redo', 'Redo (Ctrl+Y)', !stacks?.redo) : '';
  $('#themebox').innerHTML = act('settings', 'gear', 'Settings (Ctrl+,)', false) + act('theme', 'theme', 'Light / dark', false);
  $('#topbar').classList.toggle('hidden', !editing && !open);
  $('#actions').innerHTML = editing ? (lib ? '' : act('check', 'check', S.view === 'sch' ? 'Check the schematic (ERC)' : 'Check the board (DRC)', false, S.view === 'sch' ? 'ERC' : 'DRC'))
    + (S.view === 'brd' ? act('ratsnest', 'rats', 'Ratsnest: pour the copper areas again and recalculate the airwires', !st.brd, 'Ratsnest')
      + act('unpour', 'unpour', 'Un-pour: show copper areas as outlines only (Ratsnest fills them again)', !st.brd || !painter.pours?.length, 'Un-pour')
      +act('airwires', 'airwires', 'Update the airwires only: copper areas are not poured again', !st.brd, 'Airwires') : '')
    + (S.view === 'brd' ? act('preview', 'preview','Preview the board as it will be manufactured', !st.brd, 'Preview') : '')
    + (S.view === 'brd' ? act('view3d', 'view3d', 'See the board in 3D', !st.brd, '3D') : '')
    + (S.view === 'brd' ? act('export', 'export', 'Make factory files (Gerber, drill, parts list)', !st.brd, 'Export') : '')
    + act('image', 'rect', 'Save a picture of this view', false)
    + act('more', 'more', 'Printing, lists, settings, scripts', false) : '';

  $('#tools').innerHTML = TOOLS.map(t => {
    if (!t) return '<hr>';
    if (!toolFits(t)) return '';
    return `<button data-tool="${t[0]}" title="${t[1]}${t[2] ? ` (${t[2]})` : ''}" class="${S.tool === t[0] ? 'on' : ''}">${icon(t[0])}</button>`;
  }).join('');

  const missing = editing && (!st[S.view] || (lib && !st.lib?.target?.[1]));
  $('#empty').classList.toggle('hidden', !missing);
  if (missing) {
    $('#empty').innerHTML = S.view === 'brd'
      ? `<div>This design has no board yet.</div><button class="btn primary" data-act="makeboard">Create a board from the schematic</button>`
      : S.view === 'sch' ? '<div>There is no schematic here.</div><button class="btn primary" data-act="new">Start a new design</button>'
        : st.lib ? '<div>Pick a symbol or footprint on the right, or make one.</div><div class="row"><button class="btn primary" data-act="newsymbol">New symbol</button><button class="btn" data-act="newpackage">New footprint</button></div>'
          : '<div>Draw your own symbols, footprints and devices.</div><div class="row"><button class="btn primary" data-act="libmine">Open my parts</button><button class="btn" data-act="libopen">Open a library…</button><button class="btn" data-act="libnew">New library</button></div>';
  }
  $('#sheets').innerHTML = editing && S.view === 'sch' && st.sch
    ? Array.from({ length: st.sheets }, (_, i) => `<button data-sheet="${i}" class="${i === S.sheet ? 'on' : ''}" title="Right-click to rename or move">${esc(st.sheet_names?.[i] || `Sheet ${i + 1}`)}</button>`).join('')
      + '<button data-act="sheetadd" title="Add a sheet">+</button>' + (st.sheets > 1 ? '<button data-act="sheetdel" title="Delete this (empty) sheet">×</button>' : '')
    : editing && lib && st.lib?.target?.[1]
      ? `<button class="on">${st.lib.target[0] === 'symbols' ? 'Symbol' : 'Footprint'}: ${esc(st.lib.target[1])}</button>` : '';
  $('#designtab').textContent = lib ? 'Library' : 'Parts & nets';
  document.querySelector('.tabs [data-tab="check"]').classList.toggle('hidden', lib);
  $('#sheets').classList.toggle('hidden', !$('#sheets').innerHTML);
  $('#hint').textContent = editing ? (S.tool === 'ripup' ? ripupHint() : HINTS[S.tool] || '') + (S.view === 'brd' && S.airwires ? `  ·  ${S.airwires} airwire${S.airwires > 1 ? 's' : ''} left` : '') : '';
  $('#gridinfo').textContent = editing ? `Grid ${+S.grid.toFixed(4)} mm (${+(S.grid / 0.0254).toFixed(2)} mil)` : '';
  // Whether the schematic and board still match; only a pair has anything to say.
  const fb = $('#fbstate'), differ = st.differences;
  fb.classList.toggle('hidden', !editing || lib || differ == null);
  fb.classList.toggle('bad', differ > 0);
  fb.textContent = differ > 0 ? `F/B annotation: inconsistent (${differ})` : 'F/B annotation: active';
  fb.title = differ > 0 ? 'The schematic and board differ. Click to see and fix the differences.' : 'The schematic and board match, and changes carry across. Click to check.';
  renderOptions();
  renderPanel();
}

const GRIDS = { sch: [2.54, 1.27, 0.635, 0.254], brd: [2.54, 1.27, 0.635, 0.5, 0.254, 0.127, 0.1, 0.05] };
// The original's preset track widths.
const WIDTHS = [0.0762, 0.1016, 0.127, 0.15, 0.1524, 0.2, 0.2032, 0.254, 0.3048, 0.4064, 0.508, 0.6096, 0.8128, 1.016, 1.27];
const DRAW_LAYERS = { sch: [[97, 'Notes'], [94, 'Symbols']], symbols: [[94, 'Symbol outline'], [95, 'Names'], [96, 'Values'], [97, 'Notes']], packages: [[21, 'Silkscreen'], [51, 'Documentation'], [25, 'Names'], [27, 'Values'], [39, 'Keep clear'], [41, 'Keep copper out'], [46, 'Milling'], [20, 'Outline']], brd:[[21, 'Silkscreen top'], [22, 'Silkscreen bottom'], [20, 'Board outline'], [51, 'Documentation'], [41, 'Keep copper out (top)'], [42, 'Keep copper out (bottom)'], [1, 'Top copper'], [16, 'Bottom copper']] };

function renderOptions() {
  const el = $('#options');
  if (S.screen !== 'edit') { el.innerHTML = ''; return; }
  const t = S.tool;
  const base = S.view === 'lib' ? GRIDS[libKind() === 'packages' ? 'brd' : 'sch'] : GRIDS[S.view];
  const grids = [...new Set([...base, +S.grid.toFixed(4)])].sort((a, b) => b - a);
  let h = `<label>Grid <select data-opt="grid">${grids.map(g => `<option value="${g}" ${Math.abs(g - S.grid) < 1e-6 ? 'selected' : ''}>${shownLength(g)} ${S.units || 'mm'}</option>`).join('')}</select></label>`;
  const option = (key, label, list) => `<label>${label} <select data-opt="${key}">${list.map(([v, l]) => `<option value="${v}" ${S.opts[key] === v ? 'selected' : ''}>${l}</option>`).join('')}</select></label>`;
  if (['select', 'move'].includes(t) && S.view !== 'lib') h += option('moveMode', 'Dragging traces', [['keep', 'Keep angles'], ['free', 'Stretch freely'], ['off', 'Disconnect']]);
  if (['net', 'bus', 'line', 'route'].includes(t)) {
    h += `<button class="btn" data-act="bend" title="Right-click also changes this">Bend: ${BENDS[S[bendKey()]]}</button>`;
  }
  if (t === 'route' || t === 'auto') {
    h += `<label>Width <select data-opt="width">${[...new Set([...WIDTHS, S.opts.width])].sort((a, b) => a - b).map(w => `<option value="${w}" ${w === S.opts.width ? 'selected' : ''}>${shownLength(w)} ${S.units || 'mm'}</option>`).join('')}</select></label>`;
    h += `<label>Via drill <input data-opt="drill" value="${S.opts.drill}"></label>`;
  }
  // Every copper layer of the board, inner ones included.
  const copper = [...new Set([...S.copper, S.opts.layer])].sort((a, b) => a - b);
  const layers = suffix => `<label>Layer <select data-opt="layer">${copper.map(n => `<option value="${n}" ${S.opts.layer === n ? 'selected' : ''}>${n === 1 ? `Top${suffix}` : n === 16 ? `Bottom${suffix}` : `Inner ${n}`}</option>`).join('')}</select></label>`;
  if (t === 'route') h += layers('') + option('obstacles', 'Obstacles', [['walk', 'Walk around'], ['ignore', 'Ignore']]) + option('loops', 'Remove old trace', [['yes', 'Yes'], ['no', 'No']]);
  if (['text', 'line', 'circle', 'rect', 'arc', 'dimension'].includes(t) || (t === 'polygon' && S.view === 'lib')) {
    const where = drawKey();
    h += `<label>Layer <select data-opt="drawLayer">${DRAW_LAYERS[where].map(([n, l]) => `<option value="${n}" ${S.opts.drawLayer[where] === n ? 'selected' : ''}>${l}</option>`).join('')}</select></label>`;
  }
  if (t === 'polygon' && S.view === 'brd') {
    h += layers(' copper');
    h += `<label>Signal <input data-opt="signal" value="${esc(S.opts.signal)}"></label>`;
  }
  if (t === 'via') h += `<label>Signal <input data-opt="viaSignal" value="${esc(S.opts.viaSignal)}" placeholder="under pointer"></label><label>Drill <input data-opt="drill" value="${S.opts.drill}"></label>`;
  if (t === 'change' && S.change) h += `<button class="btn" data-act="changepick" title="Choose another setting">${esc(S.change.label)} ▾</button>`;
  if (t === 'ripup') h += option('ripup', 'Rip up', [['trace', 'One trace'], ['connected', 'Connected copper']]) + '<button class="btn" data-act="ripall">Rip up everything…</button>';
  if (t === 'relayer') h += option('toLayer', 'Move to', [[0, 'The other side'], ...S.copper.map(n => [n, n === 1 ? 'Top' : n === 16 ? 'Bottom' : `Inner ${n}`])]) + `<label>Via drill <input data-opt="drill" value="${S.opts.drill}"></label>`;
  if (t === 'signal') h += `<label>Name <input data-opt="viaSignal" value="${esc(S.opts.viaSignal)}" placeholder="automatic"></label>`;
  if (t === 'miter') h += `<label>Size mm <input data-opt="miter" value="${S.opts.miter}"></label><button class="btn" data-act="miterround">${S.opts.round ? 'Rounded' : 'Straight'}</button>`;
  if (t === 'fanout') h += `<label>Width <select data-opt="width">${[...new Set([...WIDTHS, S.opts.width])].sort((a, b) => a - b).map(w => `<option value="${w}" ${w === S.opts.width ? 'selected' : ''}>${shownLength(w)} ${S.units || 'mm'}</option>`).join('')}</select></label><label>Via drill <input data-opt="drill" value="${S.opts.drill}"></label>`;
  if (['pin', 'pad', 'smd'].includes(t)) {
    const o = S.opts[t];
    const input = (k, label) => `<label>${label} <input data-opt="${t}.${k}" value="${esc(o[k])}" ${k === 'name' ? 'placeholder="automatic"' : ''}></label>`;
    const pick = (k, label, list) => `<label>${label} <select data-opt="${t}.${k}">${list.map(c => `<option value="${c}" ${String(o[k]) === String(c) ? 'selected' : ''}>${c}</option>`).join('')}</select></label>`;
    h += input('name', 'Name');
    if (t === 'pin') h += pick('length', 'Length', ['point', 'short', 'middle', 'long']) + pick('direction', 'Type', ['nc', 'in', 'out', 'io', 'oc', 'pwr', 'pas', 'hiz', 'sup']) + pick('function', 'Mark', ['none', 'dot', 'clk', 'dotclk']) + pick('visible', 'Show', ['both', 'pin', 'pad', 'off']);
    if (t === 'pad') h += input('drill', 'Drill') + input('diameter', 'Size (0 = auto)') + pick('shape', 'Shape', ['round', 'square', 'octagon', 'long', 'offset']);
    if (t === 'smd') h += input('dx', 'Width') + input('dy', 'Height') + input('roundness', 'Round %') + pick('layer', 'Layer', [1, 16]);
  }
  el.innerHTML = h;
}
const drawKey = () => (S.view === 'lib' ? libKind() || 'symbols' : S.view);

function renderPanel() {
  document.querySelectorAll('.tabs button').forEach(b => b.classList.toggle('on', b.dataset.tab === S.tab));
  const el = $('#panel');
  if (S.tab === 'layers') {
    const list = [...painter.layers.values()].sort((a, b) => a.n - b.n);
    el.innerHTML = '<div class="row" style="margin-bottom:8px"><button class="btn" data-act="alllayers">Show main</button><button class="btn" data-act="layersetup">Add or edit…</button></div>'
      + list.map(l => `<div class="layer ${l.visible ? '' : 'off'}" data-layer="${l.n}"><i style="background:${painter.color(l.n)}"></i>${esc(l.name)}<small>${l.n}</small></div>`).join('');
    return;
  }
  if (S.tab === 'design') { if (S.screen === 'edit') (S.view === 'lib' ? libraryPanel : browsePanel)(el); return; }
  if (S.tab === 'check' && S.view !== 'lib') {
    const label = S.view === 'sch' ? 'Run electrical check (ERC)' : 'Run design rule check (DRC)';
    let h = `<button class="btn primary wide" data-act="check">${label}</button><div style="height:12px"></div>`;
    if (S.view === 'brd') h += `<label class="check" style="margin-bottom:12px"><input type="checkbox" id="livedrc" ${S.prefs.liveDrc ? 'checked' : ''}> Live DRC: check after every change and while routing</label>`;
    if (S.state.sch && S.state.brd) h += '<button class="btn wide" data-act="fb">Compare schematic and board…</button><div style="height:12px"></div>';
    if (S.issues && S.issues.view === S.view) h += issuesHtml(S.issues.list);
    el.innerHTML = h;
    return;
  }
  if (S.info) {
    const info = S.info;
    el.innerHTML = `<h3>${esc(info.title)}</h3>` + info.fields.map(f => {
      let input;
      if (f.kind === 'fixed') input = `<div class="fixed">${esc(f.value) || '—'}</div>`;
      else if (f.kind === 'choice') input = `<select data-prop="${f.key}">${f.choices.map((c, i) => `<option value="${esc(c)}" ${String(c) === String(f.value) ? 'selected' : ''}>${esc(f.labels?.[i] ?? (c || '(standard)'))}</option>`).join('')}</select>`;
      else if (f.kind === 'layer') {
        const ls = [...painter.layers.values()].sort((a, b) => a.n - b.n);
        input = `<select data-prop="layer">${ls.map(l => `<option value="${l.n}" ${String(l.n) === f.value ? 'selected' : ''}>${l.n} ${esc(l.name)}</option>`).join('')}</select>`;
      } else input = `<input data-prop="${f.key}" value="${esc(f.value)}">`;
      let label = f.label;
      if (label.includes('(mm)') && (S.units || 'mm') !== 'mm' && f.value !== '' && !Number.isNaN(+f.value)) {
        label = label.replace('(mm)', `(${S.units})`);
        input = f.kind === 'fixed' ? `<div class="fixed">${shownLength(+f.value)}</div>` : `<input data-prop="${f.key}" data-length value="${shownLength(+f.value)}">`;
      }
      if (f.key === 'netname' && info.namelocked) input += '<button class="btn" data-act="renamenet">Rename in the schematic</button>';
      return `<div class="field"><span>${esc(label)}</span>${input}</div>`;
    }).join('')
      + (info.attributes ? `<div class="field"><span>Attributes</span>${info.attributes.map(a => `<div class="attr"><label title="${esc(a.name)}">${esc(a.name)}</label><input data-attr="${esc(a.name)}" value="${esc(a.value)}"><button data-delattr="${esc(a.name)}" title="Remove">×</button></div>`).join('')}<button class="btn" data-act="addattr">Add an attribute…</button></div>` : '')
      + `<div class="stack" style="margin-top:16px"><div class="row"><button class="btn wide" data-act="rot">Rotate</button><button class="btn wide" data-act="mir">Mirror</button></div>`
      + (info.gates ?? []).map(g => `<button class="btn" data-gate="${esc(g)}">Place gate ${esc(g)}</button>`).join('')
      + (info.tag === 'instance' ? '<button class="btn" data-act="replace">Replace with another part…</button>' : '')
      + (info.part ? `<button class="btn" data-act="smashit">${info.smashed ? 'Put name and value back' : 'Smash (free name and value)'}</button><button class="btn" data-act="showit">Highlight</button>` : '')
      + `<button class="btn wide" data-act="del">Delete</button></div>`;
  } else if (S.selected.size > 1) {
    const change = (k, label) => `<div class="field"><span>${label}</span><input data-change="${k}" placeholder="leave as is"></div>`;
    el.innerHTML = `<h3>${S.selected.size} objects selected</h3>${change('width', 'Line width (mm)')}${change('size', 'Text size (mm)')}${change('layer', 'Layer number')}${change('drill', 'Drill (mm)')}
      <div class="field"><span>Line up</span><div class="aligns">${[['left', 'Left'], ['center-x', 'Centre'], ['right', 'Right'], ['top', 'Top'], ['center-y', 'Middle'], ['bottom', 'Bottom'], ['distribute-x', 'Space across'], ['distribute-y', 'Space down']].map(([k, l]) => `<button class="btn" data-align="${k}">${l}</button>`).join('')}</div></div>
      <div class="stack"><div class="row"><button class="btn wide" data-act="rot">Rotate</button><button class="btn wide" data-act="mir">Mirror</button></div>
      <div class="row"><button class="btn wide" data-act="copyit">Copy</button><button class="btn wide" data-act="cutit">Cut</button></div>
      <button class="btn" data-act="dup">Duplicate</button><button class="btn" data-act="del">Delete</button></div>`;
  } else {
    el.innerHTML = `<div class="muted">Click something on the drawing to see and change its details.</div>
      <div style="height:16px"></div><div class="stack">`
      + (S.view === 'lib' ? '<button class="btn primary" data-act="showlibrary">Devices, symbols and footprints</button>'
        : '<button class="btn primary" data-act="addpart">Add a part…</button><button class="btn" data-act="makepart">Make your own part…</button>') + '</div>'
      + (S.view === 'brd' && S.corners ? cornersBox() : '');
    cornersWire(el);
  }
}

// ---------- drawing overlay ----------

let frame = 0, moving = false;
function draw(inMotion) {
  if (inMotion === true) moving = true;
  if (frame) return;
  frame = requestAnimationFrame(() => { frame = 0; const m = moving; moving = false; paintNow(m); });
}
function paintNow(inMotion) {
  const held = S.drag?.moving ? S.drag : S.carry;
  const lifting = S.view === 'brd' && !!held && !held.preview?.grip;
  // Airwires that move are drawn on top, so the picture goes without them.
  painter.liftAir = lifting || !!S.route?.air;
  painter.lifted = lifting ? S.selected : null;
  // A highlight lasts while what it picked out stays selected and at rest.
  const lit = !held && S.selected.size && S.lit?.set === S.selected ? S.lit : null;
  if (painter.lit !== lit) painter.setLit(lit);
  if (S.screen !== 'edit') return;
  backdrop();
  painter.draw(S.prefs.gridShow ? S.grid : 0, overlay, inMotion === true, () => draw());
}

// The drawing's own background, which may differ from the window's colours.
function backdrop() {
  const want = S.view === 'sch' ? S.prefs.schematicBackground : S.view === 'brd' ? S.prefs.boardBackground : 'theme';
  const stage = $('#stage');
  if ((stage.dataset.canvas || 'theme') !== want) {
    if (want === 'theme') delete stage.dataset.canvas;
    else stage.dataset.canvas = want;
    painter.stamp++;
  }
  painter.light = (stage.dataset.canvas || document.documentElement.dataset.theme) === 'light';
}

// The shapes a wire can take between two points, and the order they come in.
const BENDS = { 0: 'across, then up', 1: '45° at the pointer', 4: '45° at the start', 2: 'up, then across', 3: 'straight' };
const bendKey = () => (S.tool === 'route' ? 'routeBend' : 'bend');
const bendOrder = () => (S.tool === 'route' ? [1, 4, 0, 2, 3] : [0, 1, 4, 2, 3]).filter(n => S.prefs.bends.includes(n));

function bendPoints(a, b, style) {
  const dx = b[0] - a[0], dy = b[1] - a[1];
  if (Math.abs(dx) < 1e-6 || Math.abs(dy) < 1e-6 || style === 3) return [a, b];
  if (style === 0) return [a, [b[0], a[1]], b];
  if (style === 2) return [a, [a[0], b[1]], b];
  const d = Math.min(Math.abs(dx), Math.abs(dy));
  if (style === 4) return [a, [a[0] + Math.sign(dx) * d, a[1] + Math.sign(dy) * d], b];
  return Math.abs(dx) > Math.abs(dy)
    ? [a, [b[0] - Math.sign(dx) * d, a[1]], b]
    : [a, [a[0], b[1] - Math.sign(dy) * d], b];
}

function xform(pts, rot, at) {
  const out = [];
  for (let i = 0; i < pts.length; i += 2) {
    let x = pts[i], y = pts[i + 1];
    for (let k = 0; k < rot.turn; k++) [x, y] = [-y, x];
    if (rot.mirror) x = -x;
    out.push(x + at[0], y + at[1]);
  }
  return out;
}
const rotText = r => `${r.mirror ? 'M' : ''}R${r.turn * 90}`;

// While parts are being moved, their airwires follow them.
function stretchAirwires(ctx, p, [dx, dy]) {
  if (!p.visible(19)) return;
  const key = (x, y) => `${x.toFixed(3)} ${y.toFixed(3)}`;
  const moving = new Set((S.anchors || []).filter(a => S.selected.has(a[0])).map(a => key(a[1], a[2])));
  p.drawPrims(ctx, p.scene.filter(pr => pr.l === 19).map(pr => {
    const [ax, ay, bx, by] = pr.p;
    const a = moving.has(key(ax, ay)), b = moving.has(key(bx, by));
    return { ...pr, p: [a ? ax + dx : ax, a ? ay + dy : ay, b ? bx + dx : bx, b ? by + dy : by] };
  }));
}

const overlay = {
  get selected() { return S.selected; },
  paint(ctx, p) {
    const accent = getComputedStyle(document.documentElement).getPropertyValue('--accent').trim();
    const px = 1 / p.view.k;
    ctx.globalAlpha = 0.85;
    // A highlight is already drawn bright in the picture underneath.
    const picked = S.selected.size && !p.lit ? p.scene.filter(pr => S.selected.has(pr.o)) : [];
    const held = S.drag?.moving ? S.drag : S.carry;
    // A trace or area side held on its own changes shape instead of travelling.
    const offset = held && !held.preview?.grip ? [S.snap[0] - held.from[0], S.snap[1] - held.from[1]] : null;
    p.drawPrims(ctx, picked, accent);
    if (offset && picked.length) {
      ctx.save();
      ctx.translate(offset[0], offset[1]);
      ctx.globalAlpha = 0.6;
      p.drawPrims(ctx, picked, accent);
      ctx.restore();
    }
    ctx.globalAlpha = 1;
    if (offset && S.view === 'brd') stretchAirwires(ctx, p, offset);
    if (held?.preview) paintPreview(ctx, p, held.preview, accent);
    paintHandles(ctx, p, accent);
    if (S.ghost) {
      const moved = S.ghost.prims.map(pr => ({ ...pr, p: xform(pr.p, S.ghost.rot, S.snap) }));
      ctx.globalAlpha = 0.7;
      p.drawPrims(ctx, moved);
      ctx.globalAlpha = 1;
    }
    const line = (pts, w, color) => {
      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(w, 1.2 * px);
      ctx.beginPath();
      pts.forEach((q, i) => i ? ctx.lineTo(q[0], q[1]) : ctx.moveTo(q[0], q[1]));
      ctx.stroke();
    };
    if (S.wire) {
      const last = S.wire.pts[S.wire.pts.length - 1];
      const color = S.tool === 'net' ? p.color(91) : S.tool === 'bus' ? p.color(92) : accent;
      const w = S.tool === 'net' ? 0.1524 : S.tool === 'bus' ? 0.762 : 0.15;
      line(S.wire.pts, w, color);
      line(bendPoints(last, S.snap, ['polygon', 'group', 'signal', 'arc', 'dimension'].includes(S.tool) ? 3 : S.bend), w, color);
    }
    if (S.first?.at) line([S.first.at, S.snap], 0, accent);
    if (S.tool === 'pin') {
      const len = { point: 0, short: 2.54, middle: 5.08, long: 7.62 }[S.opts.pin.length];
      const d = [[1, 0], [0, 1], [-1, 0], [0, -1]][S.opts.pin.turn];
      line([S.snap, [S.snap[0] + d[0] * len, S.snap[1] + d[1] * len]], 0.15, p.color(94));
    }
    if (S.tool === 'pad' || S.tool === 'smd') {
      const o = S.opts[S.tool], s = S.snap;
      let w = S.tool === 'pad' ? (+o.diameter || +o.drill * 1.7) : +o.dx, h = S.tool === 'pad' ? w : +o.dy;
      if (S.tool === 'smd' && o.turn % 2) [w, h] = [h, w];
      line([[s[0] - w / 2, s[1] - h / 2], [s[0] + w / 2, s[1] - h / 2], [s[0] + w / 2, s[1] + h / 2], [s[0] - w / 2, s[1] + h / 2], [s[0] - w / 2, s[1] - h / 2]], 0, accent);
    }
    if (S.route) paintRoute(ctx, p);
    if (S.route?.air) paintAirwires(ctx, p);
    if (S.tool === 'route' && S.on) paintLand(ctx, p, S.on, accent);
    if (S.shape) {
      if (S.tool === 'circle') {
        ctx.strokeStyle = accent; ctx.lineWidth = 1.2 * px; ctx.beginPath();
        ctx.arc(S.shape[0], S.shape[1], Math.hypot(S.snap[0] - S.shape[0], S.snap[1] - S.shape[1]), 0, 7); ctx.stroke();
      } else {
        const a = S.shape, b = S.snap;
        line([a, [b[0], a[1]], b, [a[0], b[1]], a], 0, accent);
      }
    }
    if (S.box) {
      const { a, b } = S.box;
      ctx.fillStyle = accent; ctx.globalAlpha = 0.1;
      ctx.fillRect(a[0], a[1], b[0] - a[0], b[1] - a[1]);
      ctx.globalAlpha = 1;
      line([a, [b[0], a[1]], b, [a[0], b[1]], a], 0, accent);
    }
    // Cursor mark on the snapped point while placing something.
    if (S.tool !== 'select' || S.ghost) {
      const m = 6 * px;
      line([[S.snap[0] - m, S.snap[1]], [S.snap[0] + m, S.snap[1]]], 0, accent);
      line([[S.snap[0], S.snap[1] - m], [S.snap[0], S.snap[1] + m]], 0, accent);
    }
  },
};

// ---------- pointer ----------

const tolerance = () => S.prefs.reach / painter.view.k;
const snapTo = (v, g) => Math.round(v / g) * g;
const round4 = v => Math.round(v * 1e4) / 1e4;

function track(e) {
  const r = $('#canvas').getBoundingClientRect();
  const px = e.clientX - r.left, py = e.clientY - r.top;
  S.px = [px, py];
  S.mouse = painter.toWorld(px, py);
  const g = e.altKey ? S.grid / 10 : S.grid;
  S.snap = [round4(snapTo(S.mouse[0], g)), round4(snapTo(S.mouse[1], g))];
  // Snap to a pin that is nearly under the pointer.
  if (S.view === 'sch' && (S.tool === 'net')) {
    const pin = S.pins.find(q => Math.hypot(q[0] - S.mouse[0], q[1] - S.mouse[1]) < Math.max(tolerance(), 0.6));
    if (pin) S.snap = [round4(pin[0]), round4(pin[1])];
  }
  // Routing takes hold of pads, vias and trace ends; Alt lets go of them.
  S.on = S.tool === 'route' && S.prefs.snapPads && !e.altKey ? landUnder(S.mouse) || (S.route?.pending ? connectNear(S.route, S.mouse) : null) : null;
  if (S.on) S.snap = [S.on[0], S.on[1]];
  const u = S.units || 'mm', places = u === 'mm' ? 3 : u === 'mil' ? 1 : 4;
  const shown = v => (v / UNIT_MM[u]).toFixed(places);
  let text = `X ${shown(S.mouse[0])}  Y ${shown(S.mouse[1])} ${u}`;
  if (S.mark) {
    const dx = S.snap[0] - S.mark[0], dy = S.snap[1] - S.mark[1];
    text += `   ·   from mark  ΔX ${shown(dx)}  ΔY ${shown(dy)}  =  ${shown(Math.hypot(dx, dy))} ${u}`;
  }
  $('#coords').textContent = text;
}

const pickAt = (pt = S.mouse) => call('pick', { x: pt[0], y: pt[1], tol: tolerance() });

async function select(ids) {
  S.selected = new Set(ids);
  S.info = S.selected.size === 1 ? await call('info', { id: ids[0] }).catch(() => null) : null;
  if (S.info && S.tab === 'check') S.tab = 'props';
  renderPanel();
  draw();
}

function ratsnestDone(n) {
  if (n === null) return;
  toast(n === true || n === 0 ? 'All connections are routed.' : `${n} airwires left.`);
  // An area that lost all its copper would otherwise just seem not to work.
  for (const g of S.gone) {
    const side = g.layer === 1 ? 'Top' : g.layer === 16 ? 'Bottom' : `Layer ${g.layer}`;
    toast(`${side} copper area of ${g.signal} is empty: nothing of ${g.signal} touches it on that layer. Add a via, or set Keep islands to yes.`, true);
  }
}

function setTool(t) {
  cancel(false);
  if (t === 'add') { openPicker(); return; }
  if (t === 'change') { openChange(); return; }
  if (t === 'ripup') { openRipup(); return; }
  if (t === 'optimize') { optimizeLines(); return; }
  if (t === 'rats') { act('ratsnest').then(ratsnestDone); return; }
  if (t === 'auto') { autorouteDialog(); return; }
  if (t === 'outline') { outlineDialog(); return; }
  if (t === 'paste') { startPaste(); return; }
  if (t === 'show' && S.selected.size === 1) { showSame([...S.selected][0]); return; }
  S.tool = t;
  if (t !== 'select' && !['move', 'rotate', 'mirror', 'copy', 'delete'].includes(t)) { S.selected.clear(); S.info = null; }
  renderChrome();
  draw();
}

function cancel(leaveTool = true) {
  const busy = S.wire || S.route || S.carry || S.ghost || S.shape || S.box || S.drag || S.first;
  // Leaving a route keeps the traces already laid, as in the original; only the
  // stretch still following the pointer is dropped.
  if (S.route) finishRoute();
  S.wire = S.carry = S.ghost = S.shape = S.box = S.drag = S.first = null;
  hideMenu();
  if (leaveTool) {
    if (!busy) {
      if (S.tool === 'select') { S.selected.clear(); S.info = null; }
      S.tool = 'select';
    } else if (['add', 'paste', 'invoke'].includes(S.tool)) S.tool = 'select';
    renderChrome();
  }
  draw();
}

async function finishWire(extra) {
  const w = S.wire;
  if (!w) return;
  S.wire = null;
  const pts = extra ? w.pts.concat(extra) : w.pts;
  const corners = pts.filter((q, i) => !i || Math.hypot(q[0] - pts[i - 1][0], q[1] - pts[i - 1][1]) > 1e-6);
  if (S.tool === 'polygon') {
    const lib = S.view === 'lib';
    await act('place', { what: 'polygon', pts: corners, layer: lib ? S.opts.drawLayer[drawKey()] : S.opts.layer, text: lib ? '' : S.opts.signal.trim(), width: lib ? 0.15 : 0.3 });
    return;
  }
  if (S.tool === 'group') { await selectInside(corners); return; }
  if (S.tool === 'signal') {
    const name = await act('signal', { pts: corners, name: S.opts.viaSignal.trim() });
    if (name) toast(`Pads joined on ${name}.`);
    return;
  }
  if (pts.length < 2) { draw(); return; }
  const kind = S.tool === 'net' ? 'net' : S.tool === 'bus' ? 'bus' : 'draw';
  const layer = kind === 'net' ? 91 : kind === 'bus' ? 92 : S.opts.drawLayer[drawKey()];
  await act('wires', { kind, layer, pts, width: layer === 20 ? 0 : 0.1524 });
}

async function clickTool() {
  const t = S.tool, at = S.snap;
  if (S.ghost?.block) {
    // A block goes down once, and is left selected.
    const made = await act('block_place', { name: S.ghost.block, x: at[0], y: at[1] });
    cancel();
    if (made?.length) await select(made);
    return;
  }
  if (S.ghost?.paste) {
    if (await act('paste', { x: at[0], y: at[1] }) === null) cancel();
    return;
  }
  if (S.ghost) {
    const g = S.ghost;
    const ok = await act('add_part', { lib: g.lib, deviceset: g.deviceset, device: g.device, x: at[0], y: at[1], rot: rotText(g.rot) });
    if (ok === null) cancel();
    return;
  }
  if (S.carry) {
    const c = S.carry;
    S.carry = null;
    await dropDrag(c);
    return;
  }
  if (['move', 'rotate', 'mirror', 'copy', 'delete'].includes(t)) {
    const ids = await pickAt();
    if (!ids.length) return;
    const id = ids[0];
    if (t === 'move') {
      const mouse = S.mouse.slice(), how = S.mods;
      await select(S.selected.has(id) ? [...S.selected] : [id]);
      S.carry = grab(mouse, at, how);
    }
    else if (t === 'rotate' || t === 'mirror') await act(t, { ids: [id] });
    else if (t === 'delete') {
      const info = await call('info', { id }).catch(() => null);
      S.selected.clear();
      if (info?.tag === 'polygon') await deleteCorner(id, S.mouse.slice());
      else await act('delete', { ids: [id] });
    }
    else {
      const made = await act('duplicate', { ids: [id], dx: 0, dy: 0 });
      if (made?.length) { await select(made); S.carry = grab(S.mouse, at, { whole: true, mode: 'off' }); draw(); }
    }
    return;
  }
  if (t === 'change') return changeClick();
  if (t === 'ripup') return ripupClick();
  if (t === 'relayer') return relayerClick();
  if (await moreClicks(t, at)) return;
  if (['net', 'bus', 'line', 'polygon', 'group', 'signal'].includes(t)) {
    if (!S.wire) { S.wire = { pts: [at] }; draw(); return; }
    const pts = bendPoints(S.wire.pts[S.wire.pts.length - 1], at, ['polygon', 'group', 'signal'].includes(t) ? 3 : S.bend);
    // A net ends by itself on a pin or another net.
    let done = false;
    if (t === 'net') {
      done = S.pins.some(q => Math.hypot(q[0] - at[0], q[1] - at[1]) < 0.01);
      if (!done) {
        const ids = await call('pick', { x: at[0], y: at[1], tol: 0.01 });
        for (const id of ids.slice(0, 3)) {
          const info = await call('info', { id }).catch(() => null);
          if (info?.tag === 'wire' && info.fields.some(f => f.key === 'netname')) { done = true; break; }
        }
      }
    }
    S.wire.pts.push(...pts.slice(1));
    if (done) await finishWire();
    else draw();
    return;
  }
  if (t === 'route') {
    const tol = Math.max(tolerance(), S.prefs.snapLength);
    if (!S.route) {
      const from = S.on ? S.snap : S.mouse;
      const hit = await call('signal_at', { x: from[0], y: from[1], tol, layer: S.opts.layer });
      if (!hit) { message('Start on a pad, trace or airwire that belongs to a signal.'); return; }
      startRoute(hit);
      return;
    }
    const r = S.route;
    // After Space, the click says where the via goes.
    if (r.pending) { await placeVia(S.on ? S.snap.slice() : at); return; }
    const near = S.on ? S.snap : S.mouse;
    const hit = await call('signal_at', { x: near[0], y: near[1], tol: tolerance(), layer: r.layer });
    if (hit && hit.signal === r.signal && hit.layer === r.layer && Math.hypot(hit.at[0] - r.last[0], hit.at[1] - r.last[1]) > 0.01) {
      if (await routeTo(hit.at)) await finishRoute();
    } else {
      await routeTo(at);
      draw();
    }
    return;
  }
  if (t === 'circle' || t === 'rect') {
    if (!S.shape) { S.shape = at; draw(); return; }
    const a = S.shape;
    S.shape = null;
    await act('place', { what: t, pts: [a, at], layer: S.opts.drawLayer[drawKey()], width: 0.15 });
    return;
  }
  if (t === 'label' || t === 'junction') { await act('place', { what: t, pts: [t === 'label' ? S.mouse : at] }); return; }
  if (t === 'hole') { await act('place', { what: 'hole', pts: [at], width: 3.2 }); return; }
  if (t === 'text') {
    const note = S.view === 'lib' ? 'Write >NAME or >VALUE where the part’s name or value should appear.' : '';
    ask('Add text', [{ key: 'text', label: 'Text', value: '' }], v => v.text.trim() && act('place', { what: 'text', pts: [at], text: v.text, layer: S.opts.drawLayer[drawKey()] }), 'OK', note);
  }
}

async function rightClick(e) {
  if (S.ghost?.paste) return;
  if (S.ghost) { S.ghost.rot.turn = (S.ghost.rot.turn + 1) % 4; draw(); return; }
  if (S.wire && ['polygon', 'group', 'signal'].includes(S.tool)) { await finishWire(); return; }
  if (S.tool === 'pin' || S.tool === 'smd') { S.opts[S.tool].turn = (S.opts[S.tool].turn + 1) % 4; draw(); return; }
  if (S.wire || S.route || ['net', 'bus', 'line', 'route'].includes(S.tool)) { actions.bend(); return; }
  if (S.carry) { await act('rotate', { ids: [...S.selected] }); if (S.carry) S.carry.asked = S.carry.preview = null; return; }
  if (S.tool === 'select') { await contextMenu(e); return; }
  const ids = await pickAt();
  if (ids.length) await act('rotate', { ids: S.selected.has(ids[0]) ? [...S.selected] : [ids[0]] });
}

const canvas = $('#canvas');

canvas.addEventListener('contextmenu', e => e.preventDefault());

canvas.addEventListener('pointerdown', async e => {
  document.activeElement?.blur();
  track(e);
  try { canvas.setPointerCapture(e.pointerId); } catch { /* no live pointer */ }
  if (e.button === 1 || (e.button === 0 && S.space)) { S.pan = [e.clientX, e.clientY]; S.panFrom = [e.clientX, e.clientY, e.button]; e.preventDefault(); return; }
  hideMenu();
  if (e.button === 2) { await rightClick(e); return; }
  if (e.button !== 0) return;
  S.mods = { arc: e.ctrlKey, whole: e.shiftKey };
  if (S.tool !== 'select' || S.ghost || S.carry) { await clickTool(); return; }
  const at = S.mouse.slice(), from = S.snap.slice(), keys = S.mods;
  const again = S.lastDown && e.timeStamp - S.lastDown.time < 400 && Math.hypot(S.px[0] - S.lastDown.px[0], S.px[1] - S.lastDown.px[1]) < 5;
  S.lastDown = { time: e.timeStamp, px: S.px.slice() };
  S.down = { at, px: S.px.slice(), released: false };
  const down = S.down;
  const ids = await pickAt(at);
  if (ids.length) {
    let next = ids[0];
    // Clicking the selected thing again reaches what lies underneath.
    const current = S.selected.size === 1 ? ids.indexOf([...S.selected][0]) : -1;
    const cycle = !e.shiftKey && !e.ctrlKey && !again && ids.length > 1 && current >= 0;
    const after = cycle ? ids[(current + 1) % ids.length] : null;
    // Shift on the one selected area drags all of it; a plain Shift-click lets it go.
    const wholeArea = e.shiftKey && heldPolygon() && ids.includes(S.info.id);
    if (wholeArea) {
      next = S.info.id;
    } else if (e.shiftKey) {
      const set = new Set(S.selected);
      set.has(next) ? set.delete(next) : set.add(next);
      await select([...set]);
    } else if (!S.selected.has(next) && !ids.some(i => S.selected.has(i))) await select([next]);
    if (!down.released) S.drag = { ...grab(at, from, keys), px: down.px, moving: false, cycle: after, drop: wholeArea };
    else if (cycle) await select([after]);
    // Stacked copper areas look like one; say there is another to reach.
    if (!cycle && ids.length > 1 && S.info?.tag === 'polygon') toast(`${S.info.title}. Click again for what lies underneath.`);
  } else {
    if (!e.shiftKey) await select([]);
    if (!down.released) S.box = { a: at, b: at, add: e.shiftKey };
  }
});

canvas.addEventListener('pointermove', e => {
  track(e);
  if (S.pan) {
    painter.view.x -= (e.clientX - S.pan[0]) / painter.view.k;
    painter.view.y += (e.clientY - S.pan[1]) / painter.view.k;
    S.pan = [e.clientX, e.clientY];
  }
  if (S.drag) {
    if (Math.hypot(S.px[0] - S.drag.px[0], S.px[1] - S.drag.px[1]) > 4) S.drag.moving = true;
  }
  previewDrag();
  previewRoute();
  if (S.box) S.box.b = S.mouse.slice();
  draw(!!S.pan);
});

canvas.addEventListener('pointerup', async e => {
  track(e);
  if (S.down) S.down.released = true;
  if (S.pan) {
    S.pan = null;
    const [x, y, button] = S.panFrom;
    // A middle click (no drag) mirrors what is being placed or carried.
    if (button === 1 && Math.hypot(e.clientX - x, e.clientY - y) < 4) {
      if (S.ghost) { S.ghost.rot.mirror = !S.ghost.rot.mirror; draw(); }
      else if (S.carry) await act('mirror', { ids: [...S.selected] });
    }
    return;
  }
  if (S.drag) {
    const d = S.drag;
    S.drag = null;
    if (d.moving) await dropDrag(d);
    else if (d.drop) await select([]);
    else if (d.cycle) await select([d.cycle]);
    else draw();
  }
  if (S.box) {
    const b = S.box;
    S.box = null;
    if (Math.hypot(b.a[0] - b.b[0], b.a[1] - b.b[1]) * painter.view.k > 5) {
      const ids = await call('pick_box', { a: b.a, b: b.b });
      await select(b.add ? [...new Set([...S.selected, ...ids])] : ids);
    } else draw();
  }
});

canvas.addEventListener('dblclick', async () => {
  if (S.wire && !['arc', 'dimension'].includes(S.tool)) await finishWire();
  else if (S.route) await finishRoute();
  else if (S.tool === 'select') {
    const area = heldPolygon(), at = S.mouse.slice(), to = S.snap.slice();
    if (area && !nearCorner(area, at) && (await pickAt()).includes(area.id)) await addCorner(area.id, at, to);
  }
});

// A notch of a wheel arrives as 40 or more; smooth wheels and touchpads send it
// in smaller pieces, which count for their share. No single event is more than
// one notch. A small movement with Ctrl is a pinch.
const NOTCH = 40;
function wheelFactor(e) {
  const size = e.deltaMode === 1 ? e.deltaY / 3 : e.deltaY / NOTCH;
  if (e.ctrlKey && Math.abs(size) < 1) return Math.exp(-e.deltaY * 0.004 * S.prefs.pinchSpeed);
  const notches = Math.max(-1, Math.min(1, size)) * (S.prefs.wheelReverse ? -1 : 1);
  return (1 + S.prefs.wheelStep / 100) ** -notches;
}

canvas.addEventListener('wheel', e => {
  e.preventDefault();
  track(e);
  painter.zoomAt(S.px[0], S.px[1], wheelFactor(e));
  draw(true);
}, { passive: false });

// The window itself never zooms, only a drawing does.
window.addEventListener('wheel', e => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });

// Called by the program for a touchpad or screen pinch (Linux).
let pinched = 1;
window.pinchBegin = () => { pinched = 1; };
// The raw finger distance alone felt far too slow, so it is raised to a power,
// 2.5 unless the settings say otherwise.
window.pinch = (scale, x, y) => {
  const factor = (scale / pinched) ** S.prefs.pinchSpeed;
  pinched = scale;
  if (!(factor > 0) || !$('#modal').classList.contains('hidden')) return;
  const under = document.elementFromPoint(x, y);
  if (under?.closest('#preview')) { previewZoom(x, y, factor); return; }
  if (under?.closest('#view3d')) { v3Zoom(x, y, factor); return; }
  if (!under?.closest('#stage')) return;
  const r = canvas.getBoundingClientRect();
  painter.zoomAt(x - r.left, y - r.top, factor);
  draw(true);
};

window.addEventListener('resize', draw);

// ---------- dialogs ----------

function modal(html, big) {
  const card = $('#modalcard');
  card.oninput = card.onchange = card.onclick = null;
  card.className = 'card' + (big ? ' big' : '');
  $('#modalcard').innerHTML = html;
  $('#modal').classList.remove('hidden');
}
const closeModal = () => { $('#modal').classList.add('hidden'); $('#modalcard').innerHTML = ''; };

function ask(title, fields, done, okLabel = 'OK', note = '') {
  modal(`<h2>${esc(title)}</h2>${note ? `<div class="muted">${esc(note)}</div>` : ''}<form id="askform" class="stack">`
    + fields.map(f => `<label class="field"><span>${esc(f.label)}</span><input name="${f.key}" value="${esc(f.value)}"></label>`).join('')
    + `<div class="buttons"><button type="button" class="btn" data-act="close">Cancel</button><button class="btn primary">${esc(okLabel)}</button></div></form>`);
  $('#askform').onsubmit = e => {
    e.preventDefault();
    const v = Object.fromEntries(new FormData(e.target));
    closeModal();
    done(v);
  };
  $('#askform input')?.focus();
}

function confirmBox(text, yes, then) {
  modal(`<h2>${esc(text)}</h2><div class="buttons"><button class="btn" data-act="close">Cancel</button><button class="btn primary" id="yes">${esc(yes)}</button></div>`);
  $('#yes').onclick = () => { closeModal(); then(); };
}
window.confirmClose = () => confirmBox('Quit without saving your changes?', 'Quit without saving', () => invoke('quit'));
const guard = then => S.state.dirty ? confirmBox('Discard unsaved changes?', 'Discard', then) : then();

function autorouteDialog() {
  if (!S.state.brd) return;
  ask('Auto-route the open connections', [
    { key: 'width', label: 'Track width (mm)', value: S.opts.width },
    { key: 'drill', label: 'Via drill (mm)', value: S.opts.drill },
    { key: 'grid', label: 'Routing grid (mm)', value: 0.254 },
  ], async v => {
    message('Routing…');
    const r = await act('autoroute', { width: +v.width, drill: +v.drill, grid: +v.grid });
    message('');
    if (r) toast(r.open ? `Routed ${r.routed}, ${r.open} still open. Move parts apart or route those by hand.` : `Routed ${r.routed} connections.`, r.open > 0);
  }, 'Route', 'A simple router: it adds copper without moving what is there. Check the result with DRC.');
}

function outlineDialog() {
  ask('Board size', [{ key: 'w', label: 'Width (mm)', value: 100 }, { key: 'h', label: 'Height (mm)', value: 80 }],
    async v => { await act('outline', { w: +v.w, h: +v.h }); painter.fit(); draw(); }, 'Set size', 'Replaces the board outline with a rectangle from the origin.');
}

let pickerTimer = 0;
function openPicker(query = '', use = null) {
  if (!use && (S.view === 'lib' || (S.view === 'sch' && !S.state.sch))) return;
  modal(`<h2>${esc(use?.title ?? 'Add a part')}</h2><input id="search" placeholder="Search: resistor, 555, header, atmega, 0603 …" value="${esc(query)}">
    <div class="picker"><div class="results" id="results"></div>
    <div class="previews"><div class="views">
      <figure><figcaption>Schematic symbol</figcaption><canvas id="psym"></canvas></figure>
      <figure><figcaption>Footprint</figcaption><canvas id="ppkg"></canvas></figure></div>
      <div id="pinfo" class="muted">Pick a part on the left.</div>
      <label class="field"><span>Variant</span><select id="variant"></select></label></div></div>
    <div class="buttons"><span class="muted" id="count" style="margin-right:auto"></span>
      <button class="btn" data-act="addfolder">Add a library folder…</button><button class="btn" data-act="makepart">Make your own…</button>
      <button class="btn" data-act="close">Cancel</button><button class="btn primary" id="placeit" disabled>${esc(use?.button ?? 'Place')}</button></div>`, true);
  let parts = [], chosen = null, preview = null;
  const show = async () => {
    const e = chosen;
    const device = $('#variant').value;
    preview = await call('preview', { lib: e.lib, deviceset: e.deviceset, device }).catch(err => { toast(String(err), true); return null; });
    if (!preview || e !== chosen) return;
    drawPreview($('#psym'), preview.symbol, preview.layers, document.documentElement.dataset.theme === 'light');
    drawPreview($('#ppkg'), preview.package, preview.layers, document.documentElement.dataset.theme === 'light');
    const pkg = e.devices.find(d => d[0] === device)?.[1];
    $('#pinfo').innerHTML = `<b>${esc(e.deviceset)}</b> · ${esc(e.lib_name)}${pkg ? ' · ' + esc(pkg) : ' · no footprint'}<br>${esc(e.description)}`;
    $('#placeit').disabled = !use && S.view === 'brd' && !pkg;
  };
  const choose = i => {
    chosen = parts[i];
    document.querySelectorAll('.result').forEach(r => r.classList.toggle('on', +r.dataset.part === i));
    $('#variant').innerHTML = chosen.devices.map(d => `<option value="${esc(d[0])}">${esc(d[0].replace(/^[-_]/, '') || '(standard)')}${d[1] ? ' — ' + esc(d[1]) : ''}</option>`).join('');
    show();
  };
  const place = () => {
    if (!chosen || !preview || $('#placeit').disabled) return;
    const device = $('#variant').value;
    closeModal();
    if (use) { use.run(chosen, device); return; }
    const prims = S.view === 'sch' ? preview.symbol : preview.package;
    S.tool = 'add';
    S.selected.clear();
    S.info = null;
    S.ghost = { lib: chosen.lib, deviceset: chosen.deviceset, device, prims, rot: { turn: 0, mirror: false } };
    renderChrome();
    draw();
  };
  const search = async () => {
    const box = $('#search');
    if (!box) return;
    const r = await call('parts', { q: box.value });
    if (!$('#results')) return;
    parts = r.parts;
    $('#results').innerHTML = parts.map((p, i) => `<button class="result" data-part="${i}"><b>${esc(p.deviceset)}</b><small>${esc(p.lib_name)} · ${esc(p.description)}</small></button>`).join('') || '<div class="muted" style="padding:8px">Nothing found.</div>';
    $('#count').textContent = `${r.total} of ${r.all} parts${r.ready ? '' : ' (still reading libraries…)'}`;
    if (parts.length) choose(0);
    if (!r.ready) { clearTimeout(pickerTimer); pickerTimer = setTimeout(search, 700); }
  };
  $('#search').oninput = () => { clearTimeout(pickerTimer); pickerTimer = setTimeout(search, 160); };
  $('#search').onkeydown = e => { if (e.key === 'Enter') place(); };
  $('#variant').onchange = show;
  $('#placeit').onclick = place;
  $('#results').onclick = e => { const b = e.target.closest('[data-part]'); if (b) choose(+b.dataset.part); };
  $('#results').ondblclick = place;
  search();
  $('#search').focus();
}

function makePartDialog() {
  modal(`<h2>Make your own part</h2><div class="muted">Describe the chip or connector; the symbol and footprint are drawn for you and saved in “my-parts”.</div>
    <form id="partform" class="stack">
    <div class="grid2"><label class="field"><span>Name</span><input name="name" placeholder="MY_SENSOR" required></label>
    <label class="field"><span>Name prefix on drawings</span><input name="prefix" value="U"></label></div>
    <label class="field"><span>Description</span><input name="description"></label>
    <label class="field"><span>Footprint style</span><select name="style"><option value="dip">Through-hole chip (DIP)</option><option value="soic">Surface-mount chip (SOIC)</option><option value="header">Pin header / connector</option><option value="chip">Two-pad surface chip</option></select></label>
    <label class="field"><span>Pins in order, one per line: name, then optionally in / out / pwr / pas</span><textarea name="pins" rows="7">VCC pwr
GND pwr
IN in
OUT out</textarea></label>
    <div class="grid2"><label class="field"><span>Pin spacing mm (blank = usual)</span><input name="pitch"></label><label class="field"><span>Row spacing mm (blank = usual)</span><input name="row"></label>
    <label class="field"><span>Drill mm</span><input name="drill"></label><label class="field"><span>Pad size mm</span><input name="pad_w"></label></div>
    <div class="buttons"><button type="button" class="btn" data-act="close">Cancel</button><button class="btn primary">Create part</button></div></form>`);
  $('#partform').onsubmit = async e => {
    e.preventDefault();
    const v = Object.fromEntries(new FormData(e.target));
    const pins = v.pins.split('\n').map(l => l.trim().split(/\s+/)).filter(p => p[0]).map(p => [p[0], ['in', 'out', 'pwr', 'pas', 'io', 'nc', 'oc'].includes(p[1]) ? p[1] : 'io']);
    const spec = { name: v.name, prefix: v.prefix, description: v.description, style: v.style, pins, pitch: +v.pitch || 0, row: +v.row || 0, drill: +v.drill || 0, pad_w: +v.pad_w || 0 };
    try {
      await call('make_part', { spec });
      closeModal();
      toast(`${v.name} is now in your parts.`);
      if (S.screen === 'edit') openPicker(v.name.replace(/ /g, '_'));
    } catch (err) { toast(String(err), true); }
  };
}

// ---------- files ----------

async function showHome() {
  cancel(false);
  S.screen = 'home';
  S.state = await invoke('call', { cmd: 'state', args: {} });
  const h = await invoke('call', { cmd: 'home', args: {} });
  const file = f => `<button class="file" data-open="${esc(f.path)}"><b>${esc(f.name)}</b><small>${esc(f.path)}</small></button>`;
  const open = S.state.sch || S.state.brd;
  if (S.view === 'lib') S.view = 'sch';
  $('#home').innerHTML = `<div class="home">
    <h1>Design circuits.<br><em>No sign-in. No subscription.</em></h1>
    <p>Schematics and circuit boards that stay on your computer. Your existing .sch, .brd and .lbr files open as they are.</p>
    <div class="cards">
      <button class="action" data-act="new">${icon('new')}<b>New design</b><span>A blank schematic with its board</span></button>
      <button class="action" data-act="openfile">${icon('open')}<b>Open a design…</b><span>Schematic, board or library</span></button>
      ${open ? `<button class="action" data-act="resume">${icon('select')}<b>Back to ${esc(S.state.name)}</b><span>${S.state.dirty ? 'Has unsaved changes' : 'Currently open'}</span></button>`
        : `<button class="action" data-act="makepart">${icon('chip')}<b>Make a part</b><span>Your own chip or connector</span></button>`}
      <button class="action" data-act="libmine">${icon('library')}<b>Library editor</b><span>Draw symbols, footprints and devices</span></button>
      <button class="action" data-act="addfolder">${icon('folder')}<b>Add part libraries</b><span>A folder of .lbr files</span></button>
    </div>
    <div class="columns">
      <div class="list"><h2>Recent</h2>${h.recent.map(file).join('') || '<div class="muted" style="padding:4px 10px 10px">Designs you open or save appear here.</div>'}</div>
      <div class="list"><h2>Found on this computer</h2>${h.found.map(file).join('') || '<div class="muted" style="padding:4px 10px 10px">No existing projects found.</div>'}</div>
    </div></div>`;
  renderChrome();
}

async function openDesign(path, view) {
  try {
    message('Opening…');
    const r = await call('open', { path });
    S.screen = 'edit';
    S.view = view || r.view;
    S.sheet = 0;
    S.tool = 'select';
    S.selected.clear();
    S.issues = null;
    if (S.view === 'lib') S.tab = 'design';
    else if (S.tab === 'design') S.tab = 'props';
    await refresh();
    fitView();
    draw();
    message('');
    if (r.note) toast(r.note, true);
    await fbWarn();
  } catch (e) {
    message('');
    toast(String(e), true);
  }
}

async function newDesign() {
  await call('new');
  S.opts.width = S.prefs.trackWidth;
  S.opts.drill = S.prefs.viaDrill;
  S.screen = 'edit';
  S.view = 'sch';
  S.sheet = 0;
  S.tool = 'select';
  S.selected.clear();
  S.issues = null;
  await refresh();
  painter.fit([-25, -40, 100, 50]);
  draw();
}

async function save(as) {
  try {
    const lib = S.view === 'lib', cmd = lib ? 'lib_save' : 'save';
    let r = await call(cmd, as ? { path: as } : {});
    if (r.need_path) {
      const path = await invoke('pick_path', lib ? { kind: 'library-save', name: 'my-library.lbr' } : { kind: 'save', name: `${S.state.name}.sch` });
      if (!path) return;
      r = await call(cmd, { path });
    }
    toast('Saved ' + r.saved.map(p => p.split(/[\\/]/).pop()).join(' and '));
    await refresh();
  } catch (e) { toast(String(e), true); }
}

async function exportFiles(groups = []) {
  const folder = await invoke('pick_path', { kind: 'folder', name: '' });
  if (!folder) return;
  try {
    const files = await call('export_some', { folder, groups });
    await exported(`${files.length} factory files written to ${folder}/${S.state.name}_manufacturing`);
  } catch (e) { toast(String(e), true); }
}

async function exportZip(groups = []) {
  let path = await invoke('pick_path', { kind: 'zip', name: `${S.state.name}_gerber.zip` });
  if (!path) return;
  if (!/\.zip$/i.test(path)) path += '.zip';
  try {
    const count = await call('export_zip', { path, groups });
    await exported(`${count} factory files zipped into ${path}`);
  } catch (e) { toast(String(e), true); }
}

// Makes the files a CAM job lists, under its names, as one zip.
async function exportJob(job) {
  job = job || await invoke('pick_path', { kind: 'cam', name: '' });
  if (!job) return;
  let path = await invoke('pick_path', { kind: 'zip', name: `${S.state.name}_gerber.zip` });
  if (!path) return;
  if (!/\.zip$/i.test(path)) path += '.zip';
  try {
    const made = await call('cam_job', { job, path });
    const left = made.left_out.length ? ` Not made: ${made.left_out.join(', ')}.` : '';
    await exported(`${made.count} files zipped into ${path}.${left}`);
  } catch (e) { toast(String(e), true); }
}

// Says what was written, unless overlapping copper areas need saying first.
async function exported(done) {
  const shorted = await call('overlaps', {});
  toast(shorted.length
    ? `Files written, but copper areas of ${shorted.join(', ')} overlap and will short. Give one a higher Rank number, or run Check.`
    : done, shorted.length > 0);
}

async function saveImage() {
  const path = await invoke('pick_path', { kind: 'image', name: `${S.state.name}-${S.view === 'sch' ? 'schematic' : 'board'}.png` });
  if (!path) return;
  // As in the original, error areas are never part of a picture or print.
  const found = S.issues;
  S.issues = null;
  paintNow();
  const c = document.createElement('canvas');
  c.width = canvas.width; c.height = canvas.height;
  const x = c.getContext('2d');
  x.fillStyle = getComputedStyle(canvas).getPropertyValue('--canvas');
  x.fillRect(0, 0, c.width, c.height);
  x.drawImage(canvas, 0, 0);
  S.issues = found;
  draw();
  try {
    await invoke('write_image', { path, data: c.toDataURL('image/png').split(',')[1] });
    toast('Picture saved.');
  } catch (e) { toast(String(e), true); }
}

async function runCheck() {
  const cmd = S.view === 'sch' ? 'erc' : 'drc';
  try {
    const list = await call(cmd);
    S.issues = { view: S.view, list, ready: true };
    S.tab = 'check';
    Marks.at = -1;
    renderPanel();
    renderMarks();
    draw();
    message(`${cmd.toUpperCase()}: ${list.length} item${list.length === 1 ? '' : 's'}`);
  } catch (e) { toast(String(e), true); }
}

async function switchView(v) {
  if (v === S.view && S.screen === 'edit') return;
  cancel(false);
  S.screen = 'edit';
  S.view = v;
  S.tool = 'select';
  S.selected.clear();
  if (v === 'lib') S.tab = 'design';
  else if (S.tab === 'design') S.tab = 'props';
  await refresh(true);
}

async function goIssue(k) {
  const i = S.issues.list[k];
  if (S.view === 'sch' && i.sheet !== S.sheet) { S.sheet = i.sheet; await refresh(); }
  painter.view.x = i.x;
  painter.view.y = i.y;
  painter.view.k = Math.max(painter.view.k, S.view === 'sch' ? 14 : 40);
  // The trace at fault is named; otherwise whatever lies there is taken.
  S.selected = new Set(i.obj?.[0] ? [i.obj[0]] : await call('pick', { x: i.x, y: i.y, tol: 0.3 }).then(ids => ids.slice(0, 1)));
  S.info = S.selected.size ? await call('info', { id: [...S.selected][0] }).catch(() => null) : null;
  renderChrome();
  showMark(k);
}

const actions = {
  ratsnest: () => setTool('rats'),
  changepick: () => openChange(),
  ripall: () => ripupAll(),
  unpour: async signal => {
    if (await act('unpour', { signal: typeof signal === 'string' ? signal : '' }) !== null) toast('Copper areas are outlines again. Ratsnest fills them.');
  },
  airwires: async () => {
    const n = await act('airwires');
    if (n === null) return;
    toast(n === 0 ? 'All connections are routed.' : `Airwires updated: ${n} left.`);
    if (S.route) findAirwire(S.route);
  },
  preview: () => openPreview(),
  view3d: () => openView3d(),
  new: () => guard(newDesign),
  openfile: () => guard(async () => { const p = await invoke('pick_path', { kind: 'open', name: '' }); if (p) openDesign(p); }),
  resume: () => { S.screen = 'edit'; if (S.view === 'lib') S.view = 'sch'; refresh(true); },
  addfolder: async () => {
    const path = await invoke('pick_path', { kind: 'folder', name: '' });
    if (path) { await call('add_folder', { path }); toast('Libraries in that folder are now searchable.'); if ($('#search')) openPicker(); }
  },
  addpart: () => openPicker(),
  makepart: makePartDialog,
  close: closeModal,
  renamenet: () => S.info?.namelocked && renameInSchematic(S.info.namelocked),
  undo: () => act('undo'), redo: () => act('redo'),
  fb: () => fbDialog(),
  save: () => save(), check: runCheck, export: () => exportDialog(), image: saveImage,
  theme: () => setTheme(document.documentElement.dataset.theme === 'light' ? 'dark' : 'light', true),
  makeboard: async () => { await act('board'); fitView(); draw(); },
  sheetadd: async () => { await act('sheet_add'); S.sheet = S.state.sheets - 1; await refresh(); painter.fit([-25, -40, 100, 50]); draw(); },
  sheetdel: () => act('sheet_delete'),
  bend: () => {
    const o = bendOrder();
    S[bendKey()] = o[(o.indexOf(S[bendKey()]) + 1) % o.length];
    renderOptions(); draw(); previewRoute();
    setPrefs({ prefs: { [S.tool === 'route' ? 'routeBend' : 'wireBend']: S[bendKey()] } });
  },
  rot: () => act('rotate', { ids: [...S.selected] }),
  mir: () => act('mirror', { ids: [...S.selected] }),
  del: () => { const ids = [...S.selected]; S.selected.clear(); return act('delete', { ids }); },
  dup: async () => { const made = await act('duplicate', { ids: [...S.selected], dx: S.grid * 2, dy: -S.grid * 2 }); if (made?.length) await select(made); },
  alllayers: async () => {
    const main = S.view === 'sch' ? [91, 92, 94, 95, 96, 97] : [1, 16, 17, 18, 19, 20, 21, 23, 25, 27, 41, 51];
    for (const l of painter.layers.values()) await call('layer', { n: l.n, visible: main.includes(l.n) });
    await refresh();
  },
};

function setTheme(t, keep) {
  document.documentElement.dataset.theme = t;
  painter.light = t === 'light';
  if (keep) localStorage.setItem('theme', t);
  renderPanel();
  draw();
}

document.addEventListener('click', async e => {
  const t = e.target.closest('[data-act],[data-tool],[data-tab],[data-view],[data-open],[data-zoom],[data-sheet],[data-layer],[data-issue],#brand');
  if (!t) return;
  const d = t.dataset;
  if (t.id === 'brand') showHome();
  else if (d.act) await actions[d.act]?.();
  else if (d.tool) setTool(d.tool);
  else if (d.tab) { S.tab = d.tab; renderPanel(); }
  else if (d.view) switchView(d.view);
  else if (d.open) (d.open.toLowerCase().endsWith('.lbr') ? guardLibrary : guard)(() => openDesign(d.open));
  else if (d.zoom) {
    const s = painter.size();
    d.zoom === 'fit' ? fitView() : painter.zoomAt(s.w / 2, s.h / 2, d.zoom === 'in' ? 1.3 : 1 / 1.3);
    draw();
  } else if (d.sheet !== undefined) { S.sheet = +d.sheet; S.selected.clear(); await refresh(true); }
  else if (d.layer !== undefined) {
    const l = painter.layers.get(+d.layer);
    await act('layer', { n: l.n, visible: !l.visible });
  } else if (d.issue !== undefined) goIssue(+d.issue);
});

document.addEventListener('change', async e => {
  const d = e.target.dataset, v = e.target.value;
  if (d.prop && S.selected.size === 1) await setField([...S.selected][0], d.prop, d.length !== undefined && !Number.isNaN(typedLength(v)) ? String(typedLength(v)) : v);
  if (d.opt === 'grid') await act('grid', { mm: +v });
  else if (d.opt === 'width') { S.opts.width = +v; rememberSize('width', +v); }
  else if (d.opt === 'drill') { S.opts.drill = +v || S.prefs.viaDrill; rememberSize('drill', S.opts.drill); }
  else if (d.opt === 'layer') { if (S.route) await switchLayer(+v); else { S.opts.layer = +v; draw(); } }
  else if (d.opt === 'drawLayer') S.opts.drawLayer[drawKey()] = +v;
  else if (d.opt === 'signal') S.opts.signal = v;
  else if (d.opt === 'viaSignal') S.opts.viaSignal = v;
  else if (d.opt === 'toLayer') S.opts.toLayer = +v;
  else if (d.opt === 'ripup') { S.opts.ripup = v; renderChrome(); }
  else if (['moveMode', 'obstacles', 'loops'].includes(d.opt)) { S.opts[d.opt] = v; setPrefs({ prefs: { [d.opt]: v } }); previewRoute(); }
  else if (d.opt === 'miter') S.opts.miter = +v || 1.27;
  else if (d.opt?.includes('.')) { const [tool, k] = d.opt.split('.'); S.opts[tool][k] = k === 'layer' ? +v : v; draw(); }
  if (d.attr !== undefined) await act('attribute', { id: [...S.selected][0], name: d.attr, value: v });
  if (d.change && v.trim()) { const n = await act('change', { ids: [...S.selected], key: d.change, value: v.trim() }); if (n) toast(`Changed ${n}.`); }
});

// ---------- keyboard and command line ----------

async function command(text) {
  const [word, ...rest] = text.trim().split(/\s+/);
  if (!word) return;
  const w = word.toUpperCase(), arg = rest.join(' ');
  if (await extraCommand(w, arg, rest)) return;
  // Anything with coordinates or several commands is run as a script.
  if (/[(;]/.test(text)) return runScript(text);
  if (w === 'CHANGE' && !rest.length) return openChange();
  if (w === 'OPTIMIZE' && !rest.length) return optimizeLines();
  if (w === 'CHANGE' && rest.length === 2) return startChange(rest[0].toLowerCase(), rest[1], `${rest[0]} → ${rest[1]}`);
  if (w === 'SHOW' && arg) return showName(arg.replace(/'/g, ''));
  const byName = ['ROTATE', 'MIRROR', 'DELETE', 'SMASH', 'LOCK', 'ATTRIBUTE', 'CLASS', 'EDIT', 'LAYER', 'CHANGE'].includes(w) && rest.length;
  if (byName || (['NAME', 'VALUE'].includes(w) && rest.length > 1)) return runScript(text);
  if (w === 'CUT') return clipboard('cut');
  if (w === 'PASTE') return startPaste();
  if (w === 'PRINT') return printDialog();
  if ((w === 'SET' && !arg) || w === 'OPTIONS') return settingsDialog();
  if (w === 'CLASS') return classesDialog();
  if (w === 'SCRIPT') return scriptDialog();
  if (w === 'ATTRIBUTE') return actions.addattr();
  const tool = { MOVE: 'move', ROTATE: 'rotate', MIRROR: 'mirror', COPY: 'copy', DELETE: 'delete', NET: 'net', BUS: 'bus', LABEL: 'label', JUNCTION: 'junction', ROUTE: 'route', POLYGON: 'polygon', HOLE: 'hole', TEXT: 'text', WIRE: 'line', CIRCLE: 'circle', RECT: 'rect', ARC: 'arc', SPLIT: 'split', MITER: 'miter', SMASH: 'smash', GROUP: 'group', PINSWAP: 'pinswap', GATESWAP: 'gateswap', VIA: 'via', SIGNAL: 'signal', MEANDER: 'meander', FANOUT: 'fanout', DIMENSION: 'dimension', FRAME: 'frame', PIN: 'pin', PAD: 'pad', SMD: 'smd', INFO: 'select', SHOW: 'show' }[w];
  if (tool) {
    const t = TOOLS.find(x => x && x[0] === tool);
    if (t && !toolFits(t)) return toast(`${w} does not work in this view.`, true);
    if (w === 'POLYGON' && arg) S.opts.signal = arg;
    return setTool(tool);
  }
  if (w === 'ADD') return openPicker(arg);
  if (w === 'UNDO') return act('undo');
  if (w === 'REDO') return act('redo');
  if (w === 'ERC') { await switchView('sch'); return runCheck(); }
  if (w === 'DRC') { await switchView('brd'); return runCheck(); }
  if (w === 'BOARD') { await switchView('brd'); return S.state.brd || actions.makeboard(); }
  if (w === 'SCHEMATIC') return switchView('sch');
  if (w === 'RATS' || (w.length > 2 && 'RATSNEST'.startsWith(w))) return setTool('rats');
  if (w === 'MANUFACTURING' || w === 'PREVIEW') { await switchView('brd'); return openPreview(); }
  if (w === '3D') { await switchView('brd'); return openView3d(); }
  if (w === 'STEP') { await switchView('brd'); return exportStep(); }
  if (w === 'AUTO') return autorouteDialog();
  if (w === 'RIPUP' && arg.startsWith('@')) return actions.unpour(arg.slice(1).trim());
  if (w === 'RIPUP') return arg === '*' || arg.toUpperCase() === 'ALL' ? act('ripup', { ids: [] }) : setTool('ripup');
  if (w === 'WRITE') return save();
  if (w === 'CAM' || w === 'EXPORT') { await switchView('brd'); return exportDialog(); }
  if (w === 'WINDOW') { fitView(); return draw(); }
  if (w === 'OUTLINE') {
    const [a, b] = rest.map(Number);
    return a && b ? act('outline', { w: a, h: b }) : outlineDialog();
  }
  if (w === 'GRID') {
    const m = arg.toLowerCase().match(/^([\d.]+)\s*(mm|mil|inch|in)?$/);
    if (!m) return toast('Use for example:  GRID 0.5mm  or  GRID 50mil', true);
    const mm = +m[1] * ({ mil: 0.0254, inch: 25.4, in: 25.4 }[m[2]] || 1);
    return act('grid', { mm });
  }
  if (w === 'DISPLAY') {
    const all = arg.toUpperCase() === 'ALL', none = arg.toUpperCase() === 'NONE';
    for (const l of painter.layers.values()) {
      let on = l.visible;
      if (all) on = true;
      if (none) on = false;
      for (const x of rest) {
        const n = Math.abs(parseInt(x, 10));
        if (n === l.n || x.toLowerCase() === l.name.toLowerCase()) on = !x.startsWith('-');
      }
      if (on !== l.visible) await call('layer', { n: l.n, visible: on });
    }
    return refresh();
  }
  if (w === 'NAME' || w === 'VALUE') {
    if (S.selected.size !== 1 || !S.info) return toast('Select one object first.', true);
    const key = w === 'VALUE' ? 'value' : S.info.fields.some(f => f.key === 'name') ? 'name' : 'netname';
    const id = [...S.selected][0];
    if (arg) return setField(id, key, arg);
    if (key === 'netname' && S.info.namelocked) return renameInSchematic(S.info.namelocked);
    return ask(w === 'NAME' ? 'Rename' : 'Set value', [{ key: 'v', label: w, value: S.info.fields.find(f => f.key === key)?.value ?? '' }], v => setField(id, key, v.v));
  }
  return runScript(text);
}

$('#command').addEventListener('keydown', e => {
  if (e.key === 'Enter') { const v = e.target.value; e.target.value = ''; e.target.blur(); command(v); }
  if (e.key === 'Escape') e.target.blur();
});

document.addEventListener('keydown', async e => {
  // The preview covers the editor, so keys stay with it.
  if (!$('#preview').classList.contains('hidden')) { if (e.key === 'Escape') closePreview(); return; }
  if (!$('#view3d').classList.contains('hidden')) { if (e.key === 'Escape') { if ($('#modal').classList.contains('hidden')) closeView3d(); else closeModal(); } return; }
  const modalOpen = !$('#modal').classList.contains('hidden');
  if (e.key === 'Escape') { if (modalOpen) closeModal(); else if (S.screen === 'edit') cancel(); return; }
  if (/INPUT|SELECT|TEXTAREA/.test(document.activeElement?.tagName) || modalOpen) return;
  const k = e.key.toLowerCase();
  if (e.ctrlKey || e.metaKey) {
    if (k === 's') { e.preventDefault(); await save(); }
    else if (k === 'z' && !e.shiftKey) { e.preventDefault(); await act('undo'); }
    else if (k === 'y' || (k === 'z' && e.shiftKey)) { e.preventDefault(); await act('redo'); }
    else if (k === ',') { e.preventDefault(); settingsDialog(); }
    else if (k === 'o') { e.preventDefault(); actions.openfile(); }
    else if (k === 'n') { e.preventDefault(); actions.new(); }
    else if (S.screen === 'edit' && (k === 'c' || k === 'x')) { e.preventDefault(); await clipboard(k === 'c' ? 'copy' : 'cut'); }
    else if (S.screen === 'edit' && k === 'v') { e.preventDefault(); startPaste(); }
    else if (S.screen === 'edit' && k === 'a') { e.preventDefault(); await select([...new Set(painter.scene.filter(p => p.o && painter.visible(p.l)).map(p => p.o))]); }
    return;
  }
  if (S.screen !== 'edit') return;
  if (e.key === ' ') {
    e.preventDefault();
    if (S.route || S.tool === 'route') await switchLayer();
    else S.space = true;
    return;
  }
  if (e.key === '/') { e.preventDefault(); $('#command').focus(); return; }
  if (e.key === 'Enter') { if (S.wire) await finishWire(); else if (S.route) await completeRoute(); return; }
  if (e.key === 'Backspace' && S.route) { e.preventDefault(); routeBack(); return; }
  if (e.key === 'Backspace' && S.wire) { e.preventDefault(); if (S.wire.pts.length > 1) S.wire.pts.pop(); else S.wire = null; draw(); return; }
  if (e.key === 'Delete' || e.key === 'Backspace') { if (S.selected.size) await actions.del(); return; }
  if (k === 'f') { fitView(); draw(); return; }
  if (k === 'b') { await actions.bend(); return; }
  if (S.ghost && !S.ghost.paste && (k === 'r' || k === 'x')) { if (k === 'r') S.ghost.rot.turn = (S.ghost.rot.turn + 1) % 4; else S.ghost.rot.mirror = !S.ghost.rot.mirror; draw(); return; }
  if ((k === 'r' || k === 'x') && S.selected.size) { await (k === 'r' ? actions.rot() : actions.mir()); return; }
  const t = TOOLS.find(x => x && x[2].toLowerCase() === k && toolFits(x));
  if (t) setTool(t[0]);
});
document.addEventListener('keyup', e => { if (e.key === ' ') S.space = false; });

// ---------- start ----------

// Waits for the other scripts, which add to the functions used above.
window.addEventListener('DOMContentLoaded', async () => {
  setTheme(localStorage.getItem('theme') || 'dark');
  const launch = await invoke('startup');
  await loadPrefs();
  release.current = launch.version;
  showVersion();
  // Not waited for: starting must not depend on the network.
  if (S.prefs.checkUpdates && !launch.screenshot) checkForUpdate(false);
  await showHome();
  if (launch.open) await openDesign(launch.open, launch.view);
  else if (launch.view) { await newDesign(); if (launch.view === 'brd') await switchView('brd'); }
  if (launch.script) {
    try { await new (Object.getPrototypeOf(async () => {}).constructor)(launch.script)(); }
    catch (e) { invoke('log', { message: `script: ${e.stack || e}` }); }
  }
  if (launch.screenshot) {
    let n = 0;
    const tick = () => {
      paintNow();
      if (++n < 120) requestAnimationFrame(tick);
      else invoke('screenshot_ready');
    };
    requestAnimationFrame(tick);
  }
});
