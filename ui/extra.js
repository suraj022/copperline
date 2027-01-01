// The further tools: units, measuring, selection filter, copies in patterns,
// design blocks, variants, sheet tools, DXF, factory file choice, accepted
// checks, keyboard shortcuts and help. Uses the helpers in app.js and more.js.
'use strict';

const stored = (key, fallback) => { try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch { return fallback; } };
const keep = (key, value) => localStorage.setItem(key, JSON.stringify(value));

S.filter = stored('filter', []);
S.keys = stored('keys', {});
painter.showNames = stored('names', true);

// The measuring point, with a line to the pointer.
const paintOverlay = overlay.paint;
overlay.paint = function (ctx, p) {
  paintOverlay.call(this, ctx, p);
  if (!S.mark) return;
  const [x, y] = S.mark, r = 8 / p.view.k;
  ctx.save();
  ctx.strokeStyle = getComputedStyle(document.documentElement).getPropertyValue('--accent').trim();
  ctx.lineWidth = 1.4 / p.view.k;
  ctx.globalAlpha = 1;
  ctx.beginPath();
  ctx.moveTo(x - r, y); ctx.lineTo(x + r, y); ctx.moveTo(x, y - r); ctx.lineTo(x, y + r);
  if (S.snap) { ctx.setLineDash([4 / p.view.k, 4 / p.view.k]); ctx.moveTo(x, y); ctx.lineTo(S.snap[0], S.snap[1]); }
  ctx.stroke();
  ctx.restore();
};

// ---------- menus ----------

const KINDS = [['element', 'Parts on the board'], ['instance', 'Parts on the schematic'], ['wire', 'Wires and traces'], ['via', 'Vias'],
  ['polygon', 'Copper areas'], ['text', 'Text'], ['label', 'Labels'], ['junction', 'Junction dots'], ['circle', 'Circles'], ['rectangle', 'Boxes'],
  ['hole', 'Holes'], ['dimension', 'Dimensions']];

// Items added to the right-click menu.
function extraMenu(items, info, at, mouse) {
  const ids = [...S.selected];
  const more = [];
  if (ids.length) {
    more.push(['Copies in rows or a circle…', () => arrayDialog(ids)]);
    more.push(['Save as a design block…', () => saveBlockDialog(ids, at)]);
    more.push(['Save as a named group…', () => saveGroupDialog(ids)]);
  }
  if (S.view === 'sch' && info?.tag === 'instance') {
    more.push(['Draw nets out of its pins…', () => breakoutDialog(ids)]);
    more.push(['Connect its pins to the busses', async () => { const n = await act('pins_to_bus', { ids }); if (n) toast(`Connected ${n} pin${n === 1 ? '' : 's'}.`); }]);
  }
  if (info?.tag === 'polygon') more.push(['Turn this area back into lines', () => act('to_lines', { id: info.id })]);
  if (info?.tag === 'wire') {
    if (S.view === 'brd' && info.fields.some(f => f.key === 'netname')) more.push(['Tidy this signal’s traces', () => tidy(ids)]);
    more.push(['Close lines into a copper area…', () => polygonizeDialog(ids)]);
  } else if (ids.length > 2) {
    more.push(['Close lines into an area…', () => polygonizeDialog(ids)]);
    if (S.view === 'brd') more.push(['Tidy the selected traces', () => tidy(ids)]);
  }
  if (S.view === 'brd') more.push(['Connect the nearest airwire', () => routeOne(mouse)]);
  if (ids.length === 1) more.push(['Copy this one’s settings', () => { S.matchFrom = ids[0]; toast('Now select other objects and choose “Apply copied settings”.'); }]);
  if (S.matchFrom && ids.length) more.push(['Apply copied settings', async () => {
    const n = await act('match', { from: S.matchFrom, ids });
    if (n !== null) toast(n === true || !n ? 'They already match.' : `Changed ${n} setting${n === 1 ? '' : 's'}.`);
  }]);
  more.push([S.mark ? 'Move the measuring point here' : 'Measure from here', () => { S.mark = at; draw(); toast('The status bar now shows distances from this point. Press Esc to stop.'); }, 'MARK']);
  return [...items, null, ...more];
}

// Items added to the More menu.
function extraMore(items) {
  const own = [null];
  if (S.view !== 'lib') {
    own.push(['Design blocks…', blocksDialog], ['Named groups…', groupsDialog], ['Selection filter…', filterDialog]);
    if (S.state.sch) own.push(['Assembly variants…', variantsDialog]);
    if (S.state.sch && S.state.brd) own.push(['Compare schematic and board…', fbDialog]);
    own.push(['Drawing description…', descriptionDialog], ['Bring in a DXF drawing…', dxfImportDialog], ['Save as DXF…', dxfExport]);
  }
  if (S.view === 'brd' && S.state.brd) own.push(['3D view of the board', openView3d], ['Save as a 3D file (STEP)…', exportStep], ['Autodesk 3D models…', modelsDialog]);
  if (S.view === 'brd') own.push([painter.showNames ? 'Hide pad and track names' : 'Show pad and track names', () => {
    painter.showNames = !painter.showNames;
    keep('names', painter.showNames);
    painter.stamp++;
    draw();
  }]);
  own.push(['Settings…', () => settingsDialog()], ['Units…', unitsDialog], ['Keyboard shortcuts…', keysDialog], ['Help', helpDialog, 'F1']);
  return [...items, ...own];
}

// Typed commands; true when handled here.
async function extraCommand(w, arg, rest) {
  if (w === 'MARK') { S.mark = S.mark && !arg ? null : (S.snap || [0, 0]).slice(); draw(); return true; }
  if (w === 'HELP') { helpDialog(); return true; }
  if (w === 'ASSIGN') {
    if (rest.length >= 2) { S.keys[keyName(rest[0])] = rest.slice(1).join(' ').replace(/^'|'$/g, ''); keep('keys', S.keys); toast('Shortcut saved.'); } else keysDialog();
    return true;
  }
  if (w === 'ARRAY') { if (S.selected.size) arrayDialog([...S.selected]); else toast('Select what to copy first.', true); return true; }
  if (w === 'PINBREAKOUT') { if (S.selected.size) breakoutDialog([...S.selected]); else toast('Select a part first.', true); return true; }
  if (w === 'PINTOBUS') { await act('pins_to_bus', { ids: [...S.selected] }); return true; }
  if (w === 'POLYGONIZE') { polygonizeDialog([...S.selected]); return true; }
  if (w === 'VARIANT') { variantsDialog(); return true; }
  if (w === 'DESCRIPTION') { descriptionDialog(); return true; }
  if (w === 'UNITS' && /^(mm|mil|inch)$/i.test(arg)) { setUnits(arg.toLowerCase()); return true; }
  return false;
}

// ---------- units ----------

function setUnits(u) {
  S.units = u;
  keep('units', u);
  renderChrome();
  renderPanel();
}

function unitsDialog() {
  modal(`<h2>Units</h2><div class="muted">Used for positions, sizes and the grid. Files are always saved the same way.</div><div class="stack" style="margin-top:12px">${[['mm', 'Millimetres'], ['mil', 'Mils (thousandths of an inch)'], ['inch', 'Inches']].map(([u, l]) => `<button class="btn ${S.units === u ? 'primary' : ''}" data-units="${u}">${l}</button>`).join('')}</div>`);
  $('#modalcard').onclick = e => { const b = e.target.closest('[data-units]'); if (b) { closeModal(); setUnits(b.dataset.units); } };
}

// ---------- copies ----------

function arrayDialog(ids) {
  const step = shownLength(Math.max(S.grid * 4, 2.54));
  modal(`<h2>Copies in a pattern</h2><form id="arrayform" class="stack">
    <label class="field"><span>Pattern</span><select name="mode"><option value="grid">Rows and columns</option><option value="circle">Circle</option></select></label>
    <div data-mode="grid" class="stack"><label class="field"><span>Columns</span><input name="columns" value="4"></label><label class="field"><span>Rows</span><input name="rows" value="1"></label>
      <label class="field"><span>Across (${S.units})</span><input name="dx" value="${step}"></label><label class="field"><span>Up (${S.units})</span><input name="dy" value="${step}"></label></div>
    <div data-mode="circle" class="stack hidden"><label class="field"><span>How many in all</span><input name="count" value="8"></label>
      <label class="field"><span>Centre X (${S.units})</span><input name="cx" value="0"></label><label class="field"><span>Centre Y (${S.units})</span><input name="cy" value="0"></label></div>
    <div class="buttons"><button type="button" class="btn" data-act="close">Cancel</button><button class="btn primary">Make copies</button></div></form>`);
  const form = $('#arrayform');
  if (S.mark) { form.cx.value = shownLength(S.mark[0]); form.cy.value = shownLength(S.mark[1]); }
  form.mode.onchange = () => form.querySelectorAll('[data-mode]').forEach(d => d.classList.toggle('hidden', d.dataset.mode !== form.mode.value));
  form.onsubmit = async e => {
    e.preventDefault();
    const v = Object.fromEntries(new FormData(form));
    closeModal();
    const made = await act('array', { ids, mode: v.mode, columns: +v.columns, rows: +v.rows, dx: typedLength(v.dx), dy: typedLength(v.dy), count: +v.count, cx: typedLength(v.cx), cy: typedLength(v.cy) });
    if (made) toast(`Made ${made.length ?? 0} copies.`);
  };
}

// ---------- design blocks and groups ----------

function saveBlockDialog(ids) {
  ask('Save as a design block', [{ key: 'name', label: 'Name', value: 'My block' }], async v => {
    const r = await act('block_save', { ids, name: v.name });
    if (!r) return;
    const kept = r.sch && r.brd ? 'with its schematic and board layout' : r.sch ? 'as schematic only' : 'as board layout only';
    toast(`Saved ${kept}. Insert it from More → Design blocks.`);
  }, 'Save', 'A block keeps the chosen parts with their wiring, schematic and board layout together, to drop into any design.');
}

// Shows a block under the pointer until a click puts it down.
async function startBlock(name) {
  cancel(false);
  const r = await act('block_load', { name });
  if (!r) return;
  S.tool = 'paste';
  S.selected.clear();
  S.info = null;
  S.ghost = { paste: true, block: name, prims: r.prims, rot: { turn: 0, mirror: false } };
  renderChrome();
  draw();
  const other = S.view === 'brd' ? 'its schematic goes on a sheet of its own' : 'its board layout goes in below the board’s contents';
  toast(r.sch && r.brd && S.state.sch && S.state.brd ? `Click to put it down; ${other}.` : 'Click to put it down.');
}

async function blocksDialog() {
  const names = await call('blocks').catch(() => []);
  modal(`<h2>Design blocks</h2>${names.length ? names.map(n => `<div class="row" style="margin-top:8px"><button class="btn wide" data-block="${esc(n)}">Insert “${esc(n)}”</button><button class="btn" data-drop="${esc(n)}" title="Delete this block">×</button></div>`).join('')
    : '<div class="muted">No blocks yet. Select part of a design, right-click and choose “Save as a design block”.</div>'}<div class="buttons"><button class="btn" data-act="close">Close</button></div>`);
  $('#modalcard').onclick = async e => {
    const insert = e.target.closest('[data-block]'), drop = e.target.closest('[data-drop]');
    if (insert) {
      closeModal();
      await startBlock(insert.dataset.block);
    }
    if (drop) { await act('block_delete', { name: drop.dataset.drop }); blocksDialog(); }
  };
}

const groupKey = () => `groups:${S.state.name}:${S.view}:${S.sheet}`;

// Groups remember where their objects are, since ids are new on every start.
function saveGroupDialog(ids) {
  ask('Save as a named group', [{ key: 'name', label: 'Name', value: 'Group 1' }], v => {
    const groups = stored(groupKey(), {});
    const where = painter.scene.filter(p => ids.includes(p.o) && p.p.length >= 2).map(p => [p.l, p.p[0], p.p[1]]);
    groups[v.name] = where;
    keep(groupKey(), groups);
    toast('Group saved. Pick it again from More → Named groups.');
  }, 'Save');
}

function groupsDialog() {
  const groups = stored(groupKey(), {});
  const names = Object.keys(groups);
  modal(`<h2>Named groups</h2>${names.length ? names.map(n => `<div class="row" style="margin-top:8px"><button class="btn wide" data-group="${esc(n)}">Select “${esc(n)}”</button><button class="btn" data-drop="${esc(n)}" title="Forget">×</button></div>`).join('')
    : '<div class="muted">No groups yet. Select some objects, right-click and choose “Save as a named group”.</div>'}<div class="buttons"><button class="btn" data-act="close">Close</button></div>`);
  $('#modalcard').onclick = async e => {
    const pick = e.target.closest('[data-group]'), drop = e.target.closest('[data-drop]');
    if (drop) { delete groups[drop.dataset.drop]; keep(groupKey(), groups); groupsDialog(); }
    if (!pick) return;
    closeModal();
    const wanted = new Set(groups[pick.dataset.group].map(w => w.join()));
    await select([...new Set(painter.scene.filter(p => p.o && p.p.length >= 2 && wanted.has([p.l, p.p[0], p.p[1]].join())).map(p => p.o))]);
    if (!S.selected.size) toast('Those objects have moved or are gone.', true);
  };
}

function filterDialog() {
  modal(`<h2>Selection filter</h2><div class="muted">Clicking and box-selecting only pick the ticked kinds. Tick nothing to pick everything.</div><div class="stack" style="margin-top:12px">${KINDS.map(([k, l]) => `<label class="check"><input type="checkbox" value="${k}" ${S.filter.includes(k) ? 'checked' : ''}> ${l}</label>`).join('')}</div><div class="buttons"><button class="btn" data-clear>Pick everything</button><button class="btn primary" data-apply>OK</button></div>`);
  $('#modalcard').onclick = e => {
    if (e.target.closest('[data-clear]')) S.filter = [];
    else if (e.target.closest('[data-apply]')) S.filter = [...$('#modalcard').querySelectorAll('input:checked')].map(i => i.value);
    else return;
    keep('filter', S.filter);
    closeModal();
    if (S.filter.length) toast('A selection filter is on.');
  };
}

// ---------- schematic helpers ----------

function breakoutDialog(ids) {
  modal(`<h2>Nets out of the pins</h2><div class="muted">Each unconnected pin gets a short, labelled net.</div><div class="stack" style="margin-top:12px">
    <button class="btn" data-style="pin">Name them like the pins</button><button class="btn" data-style="unique">Name them part_gate_pin</button><button class="btn" data-style="auto">Number them automatically</button></div>`);
  $('#modalcard').onclick = async e => {
    const b = e.target.closest('[data-style]');
    if (!b) return;
    closeModal();
    await act('breakout', { ids, style: b.dataset.style });
  };
}

function polygonizeDialog(ids) {
  const go = signal => act('polygonize', { ids, signal });
  if (S.view !== 'brd') return go('');
  ask('Close lines into an area', [{ key: 's', label: 'Signal (for copper layers)', value: S.opts.signal || 'GND' }], v => go(v.s), 'Make area');
}

async function variantsDialog() {
  const v = await call('variants').catch(() => null);
  if (!v) return toast('Open a schematic first.', true);
  modal(`<h2>Assembly variants</h2><div class="muted">A variant leaves some parts off. Choose one, then set “Fitted” in each part’s properties. The parts list and placement files follow it.</div>
    <div class="stack" style="margin-top:12px"><button class="btn ${v.current ? '' : 'primary'}" data-current="">Everything fitted</button>
    ${v.names.map(n => `<div class="row"><button class="btn wide ${v.current === n ? 'primary' : ''}" data-current="${esc(n)}">${esc(n)}</button><button class="btn" data-drop="${esc(n)}" title="Delete">×</button></div>`).join('')}</div>
    <form id="variantform" class="row" style="margin-top:12px"><input name="name" placeholder="New variant name"><button class="btn">Add</button></form>
    <div class="buttons"><button class="btn" data-act="close">Close</button></div>`);
  $('#variantform').onsubmit = async e => {
    e.preventDefault();
    const name = e.target.name.value.trim();
    if (await act('variant_add', { name }) !== null) await act('variant_current', { name });
    variantsDialog();
  };
  $('#modalcard').onclick = async e => {
    const c = e.target.closest('[data-current]'), d = e.target.closest('[data-drop]');
    if (c) await act('variant_current', { name: c.dataset.current });
    else if (d) await act('variant_delete', { name: d.dataset.drop });
    else return;
    variantsDialog();
  };
}

function renameSheetDialog(i) {
  ask('Sheet name', [{ key: 'name', label: 'Name', value: S.state.sheet_names?.[i] || '' }], v => { S.sheet = i; return act('sheet_rename', { name: v.name }); });
}

function sheetMenu(e, i) {
  const move = async to => { S.sheet = i; if (await act('sheet_move', { to }) !== null) { S.sheet = to; await refresh(); } };
  const items = [['Rename…', () => renameSheetDialog(i)]];
  if (i > 0) items.push(['Move left', () => move(i - 1)]);
  if (i + 1 < S.state.sheets) items.push(['Move right', () => move(i + 1)]);
  showMenu(e.clientX, e.clientY - 100, items);
}

document.addEventListener('contextmenu', e => {
  const tab = e.target.closest('#sheets [data-sheet]');
  if (tab) { e.preventDefault(); sheetMenu(e, +tab.dataset.sheet); }
});

async function descriptionDialog() {
  const text = await call('description').catch(() => '');
  modal(`<h2>Drawing description</h2><form id="descform" class="stack"><textarea name="text" rows="8">${esc(text)}</textarea><div class="buttons"><button type="button" class="btn" data-act="close">Cancel</button><button class="btn primary">Save</button></div></form>`);
  $('#descform').onsubmit = e => { e.preventDefault(); const value = e.target.text.value; closeModal(); act('set_description', { text: value }); };
}

// ---------- board helpers ----------

async function routeOne(at) {
  if (await act('route_one', { x: at[0], y: at[1], width: S.opts.width, drill: S.opts.drill, grid: 0.25 }) !== null) message('Connected.');
}

async function tidy(ids) {
  const n = await act('smooth', { ids });
  if (n) toast(`Removed ${n} corner${n === 1 ? '' : 's'}.`);
}

// ---------- DXF and factory files ----------

async function dxfExport() {
  const path = await invoke('pick_path', { kind: 'dxf', name: `${S.state.name}.dxf` });
  if (path && await act('dxf_export', { path }) !== null) toast('DXF drawing saved.');
}

async function dxfImportDialog() {
  const path = await invoke('pick_path', { kind: 'dxfopen', name: '' });
  if (!path) return;
  const layers = S.view === 'brd' ? [[20, 'Board outline'], [46, 'Milling'], [21, 'Silkscreen top'], [51, 'Documentation'], [1, 'Top copper']] : [[97, 'Notes']];
  modal(`<h2>Bring in a DXF drawing</h2><form id="dxfform" class="stack"><label class="field"><span>Put it on layer</span><select name="layer">${layers.map(([n, l]) => `<option value="${n}">${l}</option>`).join('')}</select></label>
    <label class="field"><span>Line width (mm)</span><input name="width" value="0"></label><div class="buttons"><button type="button" class="btn" data-act="close">Cancel</button><button class="btn primary">Bring in</button></div></form>`);
  $('#dxfform').onsubmit = async e => {
    e.preventDefault();
    const v = Object.fromEntries(new FormData(e.target));
    closeModal();
    const n = await act('dxf_import', { path, layer: +v.layer, width: +v.width });
    if (n) { toast(`Brought in ${n} lines and circles.`); fitView(); draw(); }
  };
}

const EXPORTS = [['copper', 'Copper layers'], ['profile', 'Board outline and milling'], ['mask', 'Solder mask'], ['paste', 'Solder paste'], ['silk', 'Silkscreen'], ['drill', 'Drill files'], ['assembly', 'Parts list and placement']];

function exportDialog() {
  const chosen = stored('exports', EXPORTS.map(e => e[0]));
  modal(`<h2>Factory files</h2><div class="stack">${EXPORTS.map(([k, l]) => `<label class="check"><input type="checkbox" value="${k}" ${chosen.includes(k) ? 'checked' : ''}> ${l}</label>`).join('')}</div><div class="section" style="margin-top:14px">Or follow a CAM job</div><div class="muted">The job says which files to make and what to call them.</div><div class="row" style="margin-top:8px"><button class="btn hidden" data-job="found"></button><button class="btn" data-job="pick">Choose a CAM job…</button></div><div class="buttons"><button class="btn" data-act="close">Cancel</button><button class="btn" data-go="folder">Save to a folder…</button><button class="btn primary" data-go="zip">Save as a zip…</button></div>`);
  let found = null;
  call('cam_found').then(path => {
    const button = $('#modalcard [data-job="found"]');
    if (!path || !button) return;
    found = path;
    button.textContent = `Run ${path.split(/[\\/]/).pop()}…`;
    button.classList.remove('hidden');
  }).catch(() => {});
  $('#modalcard').onclick = async e => {
    const job = e.target.closest('[data-job]');
    if (job) {
      closeModal();
      return exportJob(job.dataset.job === 'found' ? found : null);
    }
    const go = e.target.closest('[data-go]');
    if (!go) return;
    const groups = [...$('#modalcard').querySelectorAll('input:checked')].map(i => i.value);
    if (!groups.length) return toast('Tick at least one.', true);
    keep('exports', groups);
    closeModal();
    await (go.dataset.go === 'zip' ? exportZip : exportFiles)(groups);
  };
}

// ---------- accepted check findings ----------

// The branches of the original's errors window.
const ISSUE_GROUPS = [
  ['errors', 'Errors', i => !i.approved && i.severity === 'error'],
  ['warnings', 'Warnings', i => !i.approved && i.severity !== 'error' && i.kind !== 'Airwire'],
  ['airwires', 'Airwires', i => !i.approved && i.kind === 'Airwire'],
  ['approved', 'Approved', i => i.approved],
];

function issuesHtml(list) {
  if (S.issues && !S.issues.ready && !list.length) return '<div class="muted">Checking…</div>';
  if (!list.length) return '<div>✓ No problems found.</div>';
  let h = '<div class="muted" style="margin-bottom:8px">Click one to find it.</div>';
  for (const [key, title, belongs] of ISSUE_GROUPS) {
    const group = list.map((i, k) => [i, k]).filter(([i]) => belongs(i));
    if (!group.length) continue;
    h += `<div class="issuehead"><span>${title} (${group.length})</span><button data-all="${key}">${key === 'approved' ? 'Disapprove all' : 'Approve all'}</button></div>`;
    h += group.slice(0, 300).map(([i, k]) => `<div class="issue ${i.approved ? 'accepted' : i.severity}${k === Marks.at ? ' on' : ''}" data-issue="${k}"><b>${esc(i.kind)}</b>${esc(i.message)}`
      + `<div class="issuedo">${i.fix && !i.approved ? `<button data-fix="${k}">${FIX_NAMES[i.fix]}</button>` : ''}<button data-accept="${k}">${i.approved ? 'Disapprove' : 'Approve'}</button></div></div>`).join('');
  }
  return h;
}

document.addEventListener('click', e => {
  const b = e.target.closest('[data-accept], [data-fix], [data-all]');
  if (!b) return;
  e.stopPropagation();
  if (b.dataset.fix) return fixFinding(+b.dataset.fix);
  if (b.dataset.accept) {
    const issue = S.issues.list[+b.dataset.accept];
    return approveFindings([issue], !issue.approved);
  }
  const [key, title, belongs] = ISSUE_GROUPS.find(g => g[0] === b.dataset.all);
  const group = S.issues.list.filter(belongs), on = key !== 'approved';
  confirmBox(`${on ? 'Approve' : 'Disapprove'} all ${group.length} of these?`, on ? 'Approve all' : 'Disapprove all', () => approveFindings(group, on));
}, true);

document.addEventListener('change', async e => {
  if (e.target.id !== 'livedrc') return;
  await setPrefs({ prefs: { liveDrc: e.target.checked } });
  if (!e.target.checked) S.issues = null;
  marksChanged();
  renderPanel();
  draw();
});

// ---------- keyboard shortcuts and help ----------

const keyName = text => text.split('+').map(p => p.length === 1 ? p.toUpperCase() : p[0].toUpperCase() + p.slice(1).toLowerCase()).join('+');

function pressedName(e) {
  const k = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  return [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && k.length > 1 && 'Shift', k].filter(Boolean).join('+');
}

document.addEventListener('keydown', e => {
  if (e.key === 'F1') { e.preventDefault(); e.stopImmediatePropagation(); helpDialog(); return; }
  if (e.key === 'Escape' && S.mark && $('#modal').classList.contains('hidden')) { S.mark = null; draw(); }
  if (/INPUT|SELECT|TEXTAREA/.test(document.activeElement?.tagName) || !$('#modal').classList.contains('hidden') || S.screen !== 'edit') return;
  const run = S.keys[pressedName(e)];
  if (!run) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  command(run);
}, true);

function keysDialog() {
  const list = Object.entries(S.keys);
  modal(`<h2>Keyboard shortcuts</h2><div class="muted">Give a key a command of your own, such as F3 → GRID 50mil.</div>
    <div class="stack" style="margin-top:12px">${list.map(([k, v]) => `<div class="row"><b style="min-width:90px">${esc(k)}</b><span class="wide">${esc(v)}</span><button class="btn" data-drop="${esc(k)}">×</button></div>`).join('')}</div>
    <form id="keyform" class="row" style="margin-top:12px"><input name="key" placeholder="Press a key" readonly><input name="run" placeholder="Command"><button class="btn primary">Add</button></form>
    <div class="buttons"><button class="btn" data-act="close">Close</button></div>`);
  const form = $('#keyform');
  form.key.onkeydown = e => {
    if (['Tab', 'Escape', 'Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return;
    e.preventDefault();
    form.key.value = pressedName(e);
  };
  form.onsubmit = e => {
    e.preventDefault();
    if (!form.key.value || !form.run.value.trim()) return;
    S.keys[form.key.value] = form.run.value.trim();
    keep('keys', S.keys);
    keysDialog();
  };
  $('#modalcard').onclick = e => {
    const d = e.target.closest('[data-drop]');
    if (d) { delete S.keys[d.dataset.drop]; keep('keys', S.keys); keysDialog(); }
  };
}

function helpDialog() {
  const rows = list => list.map(([a, b]) => `<tr><td><b>${esc(a)}</b></td><td>${esc(b)}</td></tr>`).join('');
  const tools = TOOLS.filter(t => t && t[2]).map(t => [t[2], t[1]]);
  modal(`<h2>Help</h2>
    <h3>Drawing</h3><table class="help">${rows([['Click', 'Select; click again for what lies beneath'], ['Right-click', 'What you can do with it'], ['Wheel or pinch', 'Zoom'], ['Space + drag', 'Move the view'], ['Alt', 'Ten times finer grid'], ['F', 'Fit everything']])}</table>
    <h3>Keys</h3><table class="help">${rows([...tools, ['R / X', 'Rotate / mirror the selection'], ['B', 'Change the bend of wires'], ['Del', 'Delete'], ['/', 'Type a command'], ['Ctrl+Z / Ctrl+Y', 'Undo / redo'], ['Ctrl+C X V', 'Copy, cut, paste'], ['Ctrl+S', 'Save'], ['Ctrl+,', 'Settings']])}</table>
    <h3>Commands</h3><p class="muted">Type after pressing /. Examples: ADD R · MOVE R1 (10 20) · GRID 0.5mm · UNITS mil · RATSNEST · DRC · 3D · STEP · ERC · MARK · ARRAY · PINBREAKOUT · PINTOBUS · POLYGONIZE · VARIANT · ASSIGN F3 'GRID 50mil'</p>
    <div class="buttons"><button class="btn primary" data-act="close">Close</button></div>`, true);
}

// ---------- SMD pad corners ----------

const cornersNote = exact => exact ? 'Every SMD pad on the board has these corners.' : 'Each pad has the corners its part drew. Move the slider to set them all.';

function cornersBox() {
  const { percent, exact } = S.corners;
  return `<div class="section" style="margin-top:20px">SMD pad corners</div>
    <div class="corners"><input type="range" id="corners" min="0" max="100" step="5" value="${percent}" aria-label="SMD pad roundness"><output id="cornersvalue">${percent}%</output></div>
    <div class="muted" id="cornersnote">${cornersNote(exact)}</div>
    <button class="btn" id="cornersreset" style="margin-top:8px" ${exact || percent ? '' : 'disabled'}>Back to each part's own</button>`;
}

// The newest slider position still to be shown; one drawing is asked for at a time.
let cornersWanted = null, cornersDrawing = false;

async function cornersShow() {
  if (cornersDrawing) return;
  cornersDrawing = true;
  try {
    while (cornersWanted !== null) {
      const corners = cornersWanted;
      cornersWanted = null;
      const sc = await call('scene', { corners });
      painter.setScene(sc.prims);
      draw();
    }
  } finally { cornersDrawing = false; }
}

function cornersWire(el) {
  const slider = el.querySelector('#corners');
  if (!slider) return;
  slider.oninput = () => {
    el.querySelector('#cornersvalue').textContent = `${slider.value}%`;
    el.querySelector('#cornersnote').textContent = cornersNote(true);
    cornersWanted = +slider.value;
    cornersShow();
  };
  slider.onchange = () => { cornersWanted = null; act('set_pad_corners', { percent: +slider.value }); };
  el.querySelector('#cornersreset').onclick = () => act('set_pad_corners', { percent: null });
}
