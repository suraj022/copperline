// CHANGE, as in the original: choose a setting and its value from a menu, then
// click whatever is to have it. A selection made beforehand gets it at once,
// like the original's change of a group. Also the tool that puts a trace on
// another layer.
'use strict';

const CHANGE_LENGTHS = {
  width: [0, 0.0762, 0.1016, 0.127, 0.1524, 0.2032, 0.254, 0.3048, 0.4064, 0.508, 0.6096, 0.8128, 1.016, 1.27],
  drill: [0.2, 0.3, 0.35, 0.4, 0.6, 0.8, 1, 1.3],
  diameter: [0, 0.6, 0.8, 1, 1.27, 1.6, 2],
  size: [0.6, 0.8, 1, 1.27, 1.778, 2.54],
  isolate: [0, 0.2, 0.254, 0.3048, 0.508, 1.016],
  spacing: [0.635, 1.27, 2.54],
  dx: [0.6, 1, 1.5, 2], dy: [0.6, 1, 1.5, 2],
};
const words = (...list) => list.map(v => [v, v[0].toUpperCase() + v.slice(1)]);
const inCopper = () => S.copper.map(n => [n, n === 1 ? 'Top copper' : n === 16 ? 'Bottom copper' : `Inner copper ${n}`]);

// [key, label, views, values or how to find them]; null draws a divider.
const CHANGEABLE = [
  ['layer', 'Layer', 'sch brd lib', () => (S.view === 'brd'
    ? inCopper().concat(DRAW_LAYERS.brd.filter(([n]) => n > 16))
    : DRAW_LAYERS[drawKey()].concat(S.view === 'lib' && libKind() === 'packages' ? [[1, 'Top copper (surface pad)'], [16, 'Bottom copper (surface pad)']] : []))],
  ['width', 'Width', 'sch brd lib', 'length'],
  ['style', 'Line style', 'sch brd lib', words('continuous', 'longdash', 'shortdash', 'dashdot')],
  ['cap', 'Arc ends', 'sch brd lib', words('round', 'flat')],
  ['class', 'Net class', 'sch brd', 'classes'],
  null,
  ['size', 'Text size', 'sch brd lib', 'length'],
  ['ratio', 'Text thickness', 'sch brd lib', [5, 8, 10, 12, 15, 20, 25].map(n => [n, `${n}%`])],
  ['font', 'Font', 'sch brd lib', words('vector', 'proportional', 'fixed')],
  ['align', 'Alignment', 'sch brd lib', words('bottom-left', 'bottom-center', 'bottom-right', 'center-left', 'center', 'center-right', 'top-left', 'top-center', 'top-right')],
  ['value', 'Value', 'sch brd', 'text'],
  ['device', 'Package', 'sch', 'per part'],
  ['technology', 'Technology', 'sch', 'per part'],
  null,
  ['drill', 'Drill', 'brd lib', 'length'],
  ['diameter', 'Pad or via size', 'brd lib', 'length'],
  ['shape', 'Pad or via shape', 'brd lib', words('round', 'square', 'octagon', 'long', 'offset')],
  ['pour', 'Area fill', 'brd', words('solid', 'hatch', 'cutout')],
  ['isolate', 'Area clearance', 'brd', 'length'],
  ['rank', 'Area priority', 'brd', [1, 2, 3, 4, 5, 6].map(n => [n, String(n)])],
  ['thermals', 'Thermal pads', 'brd', words('yes', 'no')],
  ['orphans', 'Keep islands', 'brd', words('yes', 'no')],
  ['spacing', 'Hatch spacing', 'brd', 'length'],
  ['roundness', 'Surface pad roundness', 'lib', [0, 25, 50, 75, 100].map(n => [n, `${n}%`])],
  ['dx', 'Surface pad width', 'lib', 'length'],
  ['dy', 'Surface pad height', 'lib', 'length'],
  ['length', 'Pin length', 'lib', words('point', 'short', 'middle', 'long')],
  ['direction', 'Pin type', 'lib', words('nc', 'in', 'out', 'io', 'oc', 'pwr', 'pas', 'hiz', 'sup')],
  ['function', 'Pin marking', 'lib', words('none', 'dot', 'clk', 'dotclk')],
  ['visible', 'Pin names shown', 'lib', words('both', 'pin', 'pad', 'off')],
  ['swaplevel', 'Pin swap group', 'lib', [0, 1, 2, 3, 4].map(n => [n, String(n)])],
];

const lengthLabel = (key, v) => (v === 0 && key === 'diameter' ? 'Automatic' : `${shownLength(v)} ${S.units || 'mm'}`);

// A tool's menu opens beside its button.
function menuBeside(tool) {
  const b = $(`#tools [data-tool="${tool}"]`)?.getBoundingClientRect();
  return b ? [b.right + 8, b.top] : [90, 150];
}

function openChange() {
  const at = menuBeside('change'), items = [];
  for (const entry of CHANGEABLE) {
    if (!entry) { if (items.length && items[items.length - 1]) items.push(null); continue; }
    const [key, label, views] = entry;
    if (views.split(' ').includes(S.view)) items.push([label, () => changeValues(entry, at), '›']);
  }
  showMenu(...at, items);
}

async function changeValues([key, label, , values], at) {
  if (values === 'per part') return startChange(key, null, label);
  const typed = () => ask(`Change ${label.toLowerCase()}`, [{ key: 'v', label: values === 'length' ? `${label} (${S.units || 'mm'})` : label, value: '' }], ({ v }) => {
    if (values !== 'length') return startChange(key, v.trim(), `${label} → ${v.trim()}`);
    const mm = typedLength(v);
    if (Number.isNaN(mm) || mm < 0) return toast(`"${v}" is not a length.`, true);
    startChange(key, mm, `${label} → ${lengthLabel(key, mm)}`);
  });
  if (values === 'text') return typed();
  let list = values;
  if (values === 'length') list = CHANGE_LENGTHS[key].map(v => [v, lengthLabel(key, v)]);
  else if (values === 'classes') list = (await call('classes')).map(c => [c.number, c.name || `Class ${c.number}`]);
  else if (typeof values === 'function') list = values();
  const items = list.map(([v, shown]) => [shown, () => startChange(key, v, `${label} → ${shown}`)]);
  if (values === 'length') items.push(null, ['Other…', typed]);
  showMenu(...at, items);
}

// From here on a click changes what it hits.
async function startChange(key, value, label) {
  S.change = { key, value: value === null ? null : String(value), label };
  const chosen = [...S.selected];
  if (chosen.length && value !== null) {
    const n = await act('change', { ids: chosen, key, value: String(value), drill: S.opts.drill });
    if (n !== null) toast(`Changed ${n}.`);
  }
  S.tool = 'change';
  S.selected.clear();
  S.info = null;
  renderChrome();
  renderPanel();
  draw();
}

async function changeClick() {
  const c = S.change, ids = await pickAt();
  if (!c || !ids.length) return;
  // A part's packages and technologies are its own: they are offered there.
  if (c.value === null) {
    const at = $('#canvas').getBoundingClientRect(), x = at.left + S.px[0], y = at.top + S.px[1];
    for (const id of ids) {
      const info = await call('info', { id }).catch(() => null);
      const field = info?.fields.find(f => f.key === c.key);
      if (!field) continue;
      showMenu(x, y, field.choices.map(v => [v || '(standard)', () => act('set', { id, key: c.key, value: v }), v === field.value ? '✓' : '']));
      return;
    }
    return toast(`There is no other ${c.label.toLowerCase()} to choose for this.`, true);
  }
  let why = null;
  for (const id of ids) {
    try {
      await call('change', { ids: [id], key: c.key, value: c.value, drill: S.opts.drill });
      why = null;
      break;
    } catch (e) { why = e; }
  }
  if (why) toast(String(why), true);
  await refresh();
}

// Rip up asks how much: what a click takes, or everything at once.
function openRipup() {
  const pick = mode => () => {
    S.opts.ripup = mode;
    S.tool = 'ripup';
    S.selected.clear();
    S.info = null;
    renderChrome();
    renderPanel();
    draw();
  };
  const tick = mode => (S.tool === 'ripup' && S.opts.ripup === mode ? '✓' : '');
  showMenu(...menuBeside('ripup'), [['Rip up one trace', pick('trace'), tick('trace')], ['Rip up connected copper', pick('connected'), tick('connected')], null, ['Rip up everything…', ripupAll]]);
}

const ripupHint = () => (S.opts.ripup === 'connected'
  ? 'Click a trace or via to rip up all the copper joined to it'
  : 'Click a trace to rip it up from pad or via to pad or via · Shift-click takes one straight piece');

async function ripupClick() {
  for (const id of await pickAt()) {
    const info = await call('info', { id }).catch(() => null);
    const routed = info?.tag === 'via' || (info?.tag === 'wire' && +info.fields.find(f => f.key === 'layer')?.value <= 16);
    if (!routed || !info.fields.some(f => f.key === 'netname')) continue;
    const mode = S.opts.ripup === 'trace' && S.mods.whole ? 'piece' : S.opts.ripup;
    await act('ripup', { id, mode });
    return;
  }
}

function ripupAll() {
  confirmBox('Rip up every trace and via on the board?', 'Rip up everything', async () => {
    const n = await act('ripup', { ids: [] });
    if (n !== null) toast(n ? 'Everything is ripped up. Undo brings it back.' : 'There was nothing to rip up.');
  });
}

// Lines made as few as they can be: the selected ones, or all of them.
async function optimizeLines() {
  if (!S.state[S.view]) return;
  const chosen = [...S.selected];
  const done = await act('tidy_lines', { ids: chosen });
  if (!done) return;
  const parts = [done.removed && `${done.removed} piece${done.removed > 1 ? 's' : ''} fewer`, done.closed && `${done.closed} gap${done.closed > 1 ? 's' : ''} closed`].filter(Boolean);
  const where = chosen.length ? 'the selected lines' : S.view === 'sch' ? 'this sheet' : 'the board';
  toast(parts.length ? `Optimized ${where}: ${parts.join(', ')}. Undo brings them back.` : `Nothing to optimize on ${where}.`);
}

// A net can be in many places, so renaming it in the schematic asks how far to
// go. On the board a routed trace takes its name from the schematic.
async function setField(id, key, value) {
  if (key !== 'netname') return act('set', { id, key, value });
  const r = await call('rename_info', { id }).catch(e => (toast(String(e), true), null));
  value = value.trim();
  if (!r || value === r.name) return;
  if (r.locked) { renderPanel(); return renameInSchematic(r.name); }
  if (r.pieces < 2 || !value) return act('set', { id, key, value });
  // Puts the old name back in the panel should the question be cancelled.
  renderPanel();
  const pins = r.pins.slice(0, 6).join(', ') + (r.pins.length > 6 ? ', …' : '');
  modal(`<h2>Rename ${esc(r.name)} to ${esc(value)}?</h2>
    <div class="muted">${esc(r.name)} is in ${r.pieces} places. “Only this one” renames the piece you picked${pins ? `, with the pins on it (${esc(pins)})` : ' (no pins are on it)'}.</div>
    <div class="buttons"><button class="btn" data-act="close">Cancel</button><button class="btn" id="renameone">Only this one</button><button class="btn primary" id="renameall">All of ${esc(r.name)}</button></div>`);
  $('#renameone').onclick = () => { closeModal(); act('set', { id, key: 'netname_piece', value }); };
  $('#renameall').onclick = () => { closeModal(); act('set', { id, key, value }); };
}

async function renameInSchematic(name) {
  modal(`<h2>Rename ${esc(name)} in the schematic</h2>
    <div class="muted">${esc(name)} is routed, and a routed trace takes its name from the schematic. Click the net there and change its name; the board follows.</div>
    <div class="buttons"><button class="btn" data-act="close">Cancel</button><button class="btn primary" id="gosch">Open the schematic</button></div>`);
  $('#gosch').onclick = async () => {
    closeModal();
    const id = [...S.selected][0];
    const r = id === undefined ? null : await call('rename_info', { id }).catch(() => null);
    await switchView('sch');
    if (r?.sheet != null && r.sheet !== S.sheet) { S.sheet = r.sheet; await refresh(true); }
    await showName(name, true);
  };
}

// The trace under the pointer goes to another layer, with the vias it needs.
// Shift takes only the one straight piece.
async function relayerClick() {
  for (const id of await pickAt()) {
    const info = await call('info', { id }).catch(() => null);
    const layer = +info?.fields.find(f => f.key === 'layer')?.value;
    if (info?.tag !== 'wire' || !(layer <= 16) || !info.fields.some(f => f.key === 'netname')) continue;
    const done = await act('relayer', { id, to: S.opts.toLayer, whole: !S.mods.whole, drill: S.opts.drill });
    if (done === null) return;
    const vias = [done.added && `${done.added} via${done.added > 1 ? 's' : ''} added`, done.removed && `${done.removed} removed`,
      done.on_pad && `${done.on_pad} had to sit on a surface pad`].filter(Boolean).join(', ');
    toast(`Trace moved${vias ? `: ${vias}` : ''}.`);
    return;
  }
  toast('Click a trace.', true);
}
