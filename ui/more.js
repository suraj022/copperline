// Clipboard, menus, the parts-and-nets browser, scripts and the settings
// windows. Uses the helpers in app.js.
'use strict';

// ---------- menus ----------

const hideMenu = () => $('#menu').classList.add('hidden');

// items: [label, action, hint] or null for a divider.
function showMenu(x, y, items) {
  const el = $('#menu');
  el.innerHTML = items.map((it, i) => it ? `<button data-menu="${i}">${esc(it[0])}<small>${esc(it[2] || '')}</small></button>` : '<hr>').join('');
  el.classList.remove('hidden');
  el.style.left = `${Math.max(4, Math.min(x, window.innerWidth - el.offsetWidth - 8))}px`;
  el.style.top = `${Math.max(4, Math.min(y, window.innerHeight - el.offsetHeight - 8))}px`;
  el.onclick = async e => {
    const b = e.target.closest('[data-menu]');
    if (!b) return;
    hideMenu();
    await items[+b.dataset.menu][1]();
  };
}

document.addEventListener('pointerdown', e => {
  if (!e.target.closest('#menu') && e.target !== canvas) hideMenu();
});

async function contextMenu(e) {
  const ids = await pickAt();
  if (ids.length && !ids.some(i => S.selected.has(i))) await select([ids[0]]);
  if (!ids.length) await select([]);
  const at = S.snap.slice(), mouse = S.mouse.slice();
  const info = S.info;
  const items = [];
  if (S.selected.size) {
    items.push(['Rotate', actions.rot, 'R'], ['Mirror', actions.mir, 'X'], ['Copy', () => clipboard('copy'), 'Ctrl+C'],
      ['Cut', () => clipboard('cut'), 'Ctrl+X'], ['Duplicate', actions.dup], ['Delete', actions.del, 'Del'], null);
  }
  if (info?.part) {
    items.push(['Highlight', () => showName(info.part)], [info.smashed ? 'Put name and value back' : 'Smash', actions.smashit]);
    items.push(['Add an attribute…', actions.addattr]);
    if (info.tag === 'instance') items.push(['Replace…', actions.replace]);
    for (const g of info.gates ?? []) items.push([`Place gate ${g}`, () => invokeGate(info.part, g)]);
    if (info.tag === 'element') {
      items.push(['3D model…', () => editModel(info.part)]);
      const locked = info.fields.find(f => f.key === 'locked')?.value === 'yes';
      items.push([locked ? 'Unlock' : 'Lock', () => act('set', { id: info.id, key: 'locked', value: locked ? 'no' : 'yes' })]);
    }
  } else if (info?.tag === 'polygon') {
    if (nearCorner(info, mouse)) items.push(['Delete this corner', () => deleteCorner(info.id, mouse)]);
    else items.push(['Add a corner here', () => addCorner(info.id, mouse, at)]);
  } else if (info?.tag === 'wire') {
    items.push(['Add a corner here', () => act('split', { id: info.id, x: at[0], y: at[1] })]);
    items.push(['Cut this corner', () => act('miter', { x: mouse[0], y: mouse[1], size: S.opts.miter, round: S.opts.round })]);
    if (info.fields.some(f => f.key === 'netname')) items.push(['Highlight the whole net', () => showSame(info.id)]);
    if (S.view === 'brd') items.push(['Rip up', () => act('ripup', { ids: [info.id] }), 'U']);
  }
  if (!S.selected.size) {
    items.push(['Paste', startPaste, 'Ctrl+V']);
    if (S.view !== 'lib') items.push(['Add a part…', () => openPicker(), 'A']);
    items.push(['Fit everything', () => { fitView(); draw(); }, 'F']);
  }
  showMenu(e.clientX, e.clientY, extraMenu(items, info, at, mouse));
}

// ---------- clipboard and groups ----------

async function clipboard(cmd) {
  if (!S.selected.size) return toast('Select something first.', true);
  const picked = painter.scene.filter(p => S.selected.has(p.o) && p.k !== 'g');
  let x = Infinity, y = Infinity;
  for (const pr of picked) for (let i = 0; i < pr.p.length; i += 2) { x = Math.min(x, pr.p[i]); y = Math.min(y, pr.p[i + 1]); }
  if (!isFinite(x)) x = y = 0;
  const at = [round4(snapTo(x, S.grid)), round4(snapTo(y, S.grid))];
  const ghost = picked.map(pr => ({ ...pr, p: pr.p.map((v, i) => v - at[i % 2]) }));
  const ids = [...S.selected];
  if (cmd === 'cut') S.selected.clear();
  if (await act(cmd, { ids, x: at[0], y: at[1] }) === null) return;
  S.clip = { view: S.view, prims: ghost };
  toast(`${cmd === 'cut' ? 'Cut' : 'Copied'}. Press Ctrl+V to paste.`);
}

function startPaste() {
  if (!S.clip) return toast('Nothing has been copied yet.', true);
  if (S.clip.view !== S.view) return toast('Paste where you copied from: schematic, board or library.', true);
  cancel(false);
  S.tool = 'paste';
  S.selected.clear();
  S.info = null;
  S.ghost = { paste: true, prims: S.clip.prims, rot: { turn: 0, mirror: false } };
  renderChrome();
  draw();
}

function inside(x, y, poly) {
  let odd = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [ax, ay] = poly[i], [bx, by] = poly[j];
    if ((ay > y) !== (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax) odd = !odd;
  }
  return odd;
}

async function selectInside(poly) {
  if (poly.length < 3) return draw();
  const all = new Map();
  for (const pr of painter.scene) {
    if (!pr.o || pr.k === 'g' || pr.l === 19 || !painter.visible(pr.l)) continue;
    let ok = all.get(pr.o) ?? true;
    for (let i = 0; i < pr.p.length && ok; i += 2) ok = inside(pr.p[i], pr.p[i + 1], poly);
    all.set(pr.o, ok);
  }
  S.tool = 'select';
  await select([...all].filter(x => x[1]).map(x => x[0]));
  renderChrome();
}

// ---------- the newer tools ----------

const nextLabel = name => name.replace(/(\d+)(?!.*\d)/, n => String(+n + 1));

async function partAt(tag) {
  for (const id of (await pickAt()).slice(0, 4)) {
    const info = await call('info', { id }).catch(() => null);
    if (info && (tag ? info.tag === tag : info.part)) return info;
  }
  return null;
}

async function wireAt(tags = ['wire']) {
  for (const id of (await pickAt()).slice(0, 4)) {
    const info = await call('info', { id }).catch(() => null);
    if (tags.includes(info?.tag)) return info;
  }
  return null;
}

// Clicks for tools beyond the basic ones; true when the click was used.
async function moreClicks(t, at) {
  switch (t) {
    case 'smash': {
      const p = await partAt();
      if (p) await act('smash', { ids: [p.id] });
      return true;
    }
    case 'show': {
      const ids = await pickAt();
      if (ids.length) await showSame(ids[0]);
      else await select([]);
      return true;
    }
    case 'split': {
      if (!S.first) {
        const near = S.mouse.slice();
        const w = await wireAt(['wire', 'polygon']);
        if (w) { S.first = { id: w.id, at, near }; message('Now click where the new corner goes.'); draw(); }
        return true;
      }
      const { id, near } = S.first;
      S.first = null;
      await addCorner(id, near, at);
      return true;
    }
    case 'miter':
      await act('miter', { x: S.mouse[0], y: S.mouse[1], size: S.opts.miter, round: S.opts.round });
      return true;
    case 'arc':
    case 'dimension': {
      if (!S.wire) { S.wire = { pts: [at] }; draw(); return true; }
      S.wire.pts.push(at);
      if (S.wire.pts.length < 3) { draw(); return true; }
      const { pts } = S.wire;
      S.wire = null;
      await act('place', { what: t, pts, layer: S.opts.drawLayer[drawKey()], width: 0.15 });
      return true;
    }
    case 'frame': {
      if (!S.shape) { S.shape = at; draw(); return true; }
      const a = S.shape;
      S.shape = null;
      await act('place', { what: 'frame', pts: [a, at] });
      return true;
    }
    case 'via': {
      let signal = S.opts.viaSignal.trim();
      if (!signal) signal = (await call('signal_at', { x: S.mouse[0], y: S.mouse[1], tol: Math.max(tolerance(), 0.5), layer: S.opts.layer }))?.signal;
      if (!signal) { toast('Click on a trace or pad, or type a signal name above.', true); return true; }
      await act('place', { what: 'via', pts: [at], text: signal, width: S.opts.drill });
      return true;
    }
    case 'meander': {
      const w = await wireAt();
      if (!w) return true;
      const now = w.fields.find(f => f.label === 'Routed length (mm)')?.value;
      if (!now) return true;
      ask('Lengthen this signal', [{ key: 'length', label: 'Wanted length (mm)', value: (+now + 5).toFixed(2) }],
        v => act('meander', { id: w.id, length: +v.length }), 'Lengthen', `It is ${now} mm long now. The piece you clicked is folded into a zig-zag; check the clearances afterwards.`);
      return true;
    }
    case 'fanout': {
      const p = await partAt('element');
      if (p) {
        const n = await act('fanout', { id: p.id, width: S.opts.width, drill: S.opts.drill });
        if (n) toast(`Added ${n} via${n > 1 ? 's' : ''}.`);
      }
      return true;
    }
    case 'pinswap': {
      const pin = S.pins.find(q => Math.hypot(q[0] - S.mouse[0], q[1] - S.mouse[1]) < Math.max(tolerance(), 1));
      if (!pin) { message('Click near the end of a pin.'); return true; }
      if (!S.first) { S.first = { at: pin }; draw(); return true; }
      const a = S.first.at;
      S.first = null;
      await act('pinswap', { a, b: pin });
      return true;
    }
    case 'gateswap': {
      const p = await partAt('instance');
      if (!p) return true;
      if (!S.first) { S.first = { id: p.id }; message('Now click the gate to swap it with.'); return true; }
      const a = S.first.id;
      S.first = null;
      await act('gateswap', { a, b: p.id });
      return true;
    }
    case 'pin': {
      const o = S.opts.pin;
      const extra = { length: o.length, direction: o.direction, function: o.function === 'none' ? '' : o.function, visible: o.visible === 'both' ? '' : o.visible, rot: `R${o.turn * 90}` };
      if (await act('place', { what: 'pin', pts: [at], text: o.name.trim(), extra }) !== null && o.name) { o.name = nextLabel(o.name); renderOptions(); }
      return true;
    }
    case 'pad':
    case 'smd': {
      const o = S.opts[t];
      let extra;
      if (t === 'pad') extra = { drill: +o.drill, diameter: +o.diameter, shape: o.shape };
      else extra = o.turn % 2 ? { dx: +o.dy, dy: +o.dx, roundness: +o.roundness } : { dx: +o.dx, dy: +o.dy, roundness: +o.roundness };
      if (await act('place', { what: t, pts: [at], text: o.name.trim(), layer: +o.layer || 1, extra }) !== null && o.name) { o.name = nextLabel(o.name); renderOptions(); }
      return true;
    }
    case 'invoke': {
      const g = S.invoke;
      S.tool = 'select';
      await act('invoke', { ...g, x: at[0], y: at[1] });
      return true;
    }
    default:
      return false;
  }
}

function invokeGate(part, gate) {
  cancel(false);
  S.invoke = { part, gate };
  S.tool = 'invoke';
  renderChrome();
  message(`Click where gate ${gate} of ${part} should go.`);
}

// ---------- highlighting and browsing ----------

function centreOn(ids) {
  const set = new Set(ids);
  let b = null;
  for (const pr of painter.scene) {
    if (!set.has(pr.o) || pr.k === 'g') continue;
    for (let i = 0; i < pr.p.length; i += 2) {
      const x = pr.p[i], y = pr.p[i + 1];
      b = b ? [Math.min(b[0], x), Math.min(b[1], y), Math.max(b[2], x), Math.max(b[3], y)] : [x, y, x, y];
    }
  }
  if (!b) return;
  painter.view.x = (b[0] + b[2]) / 2;
  painter.view.y = (b[1] + b[3]) / 2;
  draw();
}

// Picks out a part or net and dims the rest. The view stays where it is unless
// it was asked to find the thing.
async function showName(name, find) {
  const ids = await call('show', { name });
  if (!ids.length) return toast(`Nothing called ${name} here.`, true);
  // A net's pads belong to their parts, so they are asked for on their own.
  const pads = S.view === 'brd' ? await call('pads_on', { name }) : [];
  await select(ids);
  S.lit = litUp(new Set(ids), pads, name);
  S.lit.set = S.selected;
  message(`Showing ${name} · Esc or a click elsewhere ends it`);
  if (find) centreOn(ids);
  draw();
}

// Which names stay bright too: those saying the net's name, or lying on the part.
function litUp(ids, pads, name) {
  const boxes = [];
  if (!pads.length) {
    const found = new Map();
    for (const pr of painter.scene) {
      if (!ids.has(pr.o) || pr.k === 'g') continue;
      const b = found.get(pr.o) || [Infinity, Infinity, -Infinity, -Infinity];
      for (let i = 0; i < pr.p.length; i += 2) {
        b[0] = Math.min(b[0], pr.p[i]); b[1] = Math.min(b[1], pr.p[i + 1]);
        b[2] = Math.max(b[2], pr.p[i]); b[3] = Math.max(b[3], pr.p[i + 1]);
      }
      found.set(pr.o, b);
    }
    boxes.push(...found.values());
  }
  const want = name.toLowerCase();
  const keeps = (x, y, text) => text.toLowerCase().split('\n').includes(want)
    || boxes.some(b => x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]);
  return { ids, pads, keeps };
}

async function showSame(id) {
  const name = await call('name_of', { id });
  if (name) await showName(name);
}

let browseData = null;
async function browsePanel(el) {
  if (!S.state[S.view]) { el.innerHTML = '<div class="muted">Nothing is open.</div>'; return; }
  const data = await call('browse');
  if (S.tab !== 'design' || S.view === 'lib') return;
  browseData = data;
  const query = $('#browsefind')?.value ?? '';
  el.innerHTML = `<input id="browsefind" placeholder="Find a part or net" value="${esc(query)}"><div id="browselist"></div>`;
  $('#browsefind').oninput = browseList;
  browseList();
}

function browseList() {
  const q = $('#browsefind').value.toLowerCase();
  const rows = (list, kind) => list.map((r, i) => [r, i]).filter(([r]) => `${r.name} ${r.value ?? ''} ${r.detail}`.toLowerCase().includes(q)).slice(0, 300)
    .map(([r, i]) => `<div class="browse" data-goto="${kind}:${i}"><b>${esc(r.name)}</b><small>${esc([r.value, r.detail].filter(Boolean).join(' · '))}</small></div>`).join('')
    || '<div class="muted">None.</div>';
  $('#browselist').innerHTML = `<div class="section">Parts (${browseData.parts.length})</div>${rows(browseData.parts, 'parts')}<div class="section">${S.view === 'brd' ? 'Signals' : 'Nets'} (${browseData.nets.length})</div>${rows(browseData.nets, 'nets')}`;
}

async function goTo(kind, i) {
  const r = browseData?.[kind][i];
  if (!r) return;
  if (S.view === 'sch' && r.sheet !== S.sheet) { S.sheet = r.sheet; await refresh(); }
  painter.view.k = Math.max(painter.view.k, 8);
  await showName(r.name, true);
}

// ---------- scripts ----------

async function runScript(text, unit) {
  try {
    const r = await call('script', { text, unit: unit || S.scriptUnit || 'mm' });
    S.scriptUnit = r.unit;
    S.screen = 'edit';
    S.view = r.view;
    S.sheet = r.sheet;
    S.selected.clear();
    await refresh();
    if (r.error) toast(r.error, true);
    else message(`${r.done} command${r.done === 1 ? '' : 's'} done`);
    return r;
  } catch (e) {
    toast(String(e), true);
    await refresh();
  }
}

function scriptDialog() {
  modal(`<h2>Run commands</h2><div class="muted">One command per line, in the original’s style, for example
    <code>ADD R@starter R1 (10 20)</code>, <code>NET 'OUT' (0 0) (10 0)</code>, <code>ROTATE R90 R1</code>. One undo takes the whole run back.</div>
    <textarea class="code" id="scripttext" rows="12" spellcheck="false">${esc(S.scriptText || 'GRID mm 1.27\n')}</textarea>
    <div class="buttons"><label class="row" style="margin-right:auto">Units <select id="scriptunit">${['mm', 'mil', 'inch'].map(u => `<option ${u === (S.scriptUnit || 'mm') ? 'selected' : ''}>${u}</option>`).join('')}</select></label>
    <button class="btn" id="scriptfile">Load a .scr file…</button><button class="btn" data-act="close">Cancel</button><button class="btn primary" id="scriptrun">Run</button></div>`, false);
  $('#modalcard').classList.add('wide');
  $('#scriptfile').onclick = async () => {
    const path = await invoke('pick_path', { kind: 'script', name: '' });
    if (!path) return;
    closeModal();
    try {
      const r = await call('script', { path, unit: S.scriptUnit || 'mm' });
      S.view = r.view;
      S.sheet = r.sheet;
      await refresh(true);
      toast(r.error || `${r.done} commands done.`, !!r.error);
    } catch (e) { toast(String(e), true); }
  };
  $('#scriptrun').onclick = () => {
    S.scriptText = $('#scripttext').value;
    const unit = $('#scriptunit').value;
    closeModal();
    runScript(S.scriptText, unit);
  };
}

// ---------- output ----------

function printDialog() {
  if (S.view === 'lib') return toast('Printing works on schematics and boards.', true);
  modal(`<h2>Print to PDF</h2><div class="muted">${S.view === 'sch' ? 'One page per sheet.' : 'The layers you can see now are printed.'} A4, landscape.</div>
    <form id="pdfform" class="stack">
    <label class="field"><span>Size</span><select name="scale"><option value="0">Fit the page</option><option value="1">Real size (1:1)</option><option value="2">Twice real size</option></select></label>
    <label class="check"><input type="checkbox" name="mono">Black only</label>
    <label class="check"><input type="checkbox" name="mirror">Mirrored</label>
    <div class="buttons"><button type="button" class="btn" data-act="close">Cancel</button><button class="btn primary">Save PDF…</button></div></form>`);
  $('#pdfform').onsubmit = async e => {
    e.preventDefault();
    const v = new FormData(e.target);
    closeModal();
    const path = await invoke('pick_path', { kind: 'file-save', name: `${S.state.name}-${S.view === 'sch' ? 'schematic' : 'board'}.pdf` });
    if (!path) return;
    try {
      const made = await call('pdf', { path, scale: +v.get('scale'), mono: v.has('mono'), mirror: v.has('mirror') });
      toast(`Saved ${made}`);
    } catch (err) { toast(String(err), true); }
  };
}

function listsDialog() {
  modal(`<h2>Lists</h2><select id="listkind"><option value="partlist">Parts list</option><option value="netlist">Netlist</option><option value="pinlist">Pin list</option><option value="netscript">Net script (SIGNAL commands)</option></select>
    <pre class="code" id="listtext"></pre>
    <div class="buttons"><button class="btn" data-act="close">Close</button><button class="btn primary" id="listsave">Save to a file…</button></div>`);
  $('#modalcard').classList.add('wide');
  const show = async () => {
    const text = await call('list', { kind: $('#listkind').value }).catch(e => String(e));
    if ($('#listtext')) $('#listtext').textContent = text;
  };
  $('#listkind').onchange = show;
  $('#listsave').onclick = async () => {
    const kind = $('#listkind').value;
    const path = await invoke('pick_path', { kind: 'file-save', name: `${S.state.name}-${kind}.${kind === 'netscript' ? 'scr' : 'txt'}` });
    if (!path) return;
    try { await call('list', { kind, path }); toast('Saved.'); } catch (e) { toast(String(e), true); }
  };
  show();
}

// ---------- design settings ----------

async function rulesDialog() {
  if (!S.state.brd) return toast('Design rules belong to the board. Make a board first.', true);
  const rules = await call('rules');
  const groups = [...new Set(rules.map(r => r.group))];
  modal(`<h2>Design rules</h2><div class="muted">Sizes are written like 6mil or 0.15mm. The design rule check uses these.</div>
    <form id="rulesform" class="scroll">${groups.map(g => `<div class="section">${esc(g)}</div><div class="grid2">${rules.filter(r => r.group === g).map(r => `<label class="field"><span>${esc(r.label)}</span><input name="${r.key}" value="${esc(r.value)}"></label>`).join('')}</div>`).join('')}</form>
    <div class="buttons"><button class="btn" id="rulesload" style="margin-right:auto">Load a .dru file…</button><button class="btn" id="rulessave">Save as .dru…</button><button class="btn" data-act="close">Cancel</button><button class="btn primary" id="rulesok">Apply</button></div>`, true);
  $('#rulesok').onclick = async () => {
    const values = {};
    for (const [k, v] of new FormData($('#rulesform'))) if (v !== rules.find(r => r.key === k).value) values[k] = v;
    try {
      if (Object.keys(values).length) await call('set_rules', { values });
      closeModal();
      await refresh();
    } catch (e) { toast(String(e), true); }
  };
  $('#rulesload').onclick = async () => {
    const path = await invoke('pick_path', { kind: 'rules', name: '' });
    if (!path) return;
    const n = await act('rules_load', { path });
    if (n) { toast(`Loaded ${n} settings.`); rulesDialog(); }
  };
  $('#rulessave').onclick = async () => {
    const path = await invoke('pick_path', { kind: 'file-save', name: `${S.state.name}.dru` });
    if (!path) return;
    try { await call('rules_save', { path }); toast('Rules saved.'); } catch (e) { toast(String(e), true); }
  };
}

async function classesDialog() {
  const list = await call('classes');
  const rows = Array.from({ length: 8 }, (_, i) => list.find(c => c.number === i) || { number: i, name: i ? '' : 'default', width: 0, drill: 0, clearance: 0 });
  modal(`<h2>Net classes</h2><div class="muted">Give nets different minimum widths, clearances and drills (mm, 0 = board rules). Pick a net wire to put it in a class.</div>
    <table class="form"><tr><th>No.</th><th>Name</th><th>Width</th><th>Clearance</th><th>Drill</th></tr>
    ${rows.map(c => `<tr data-row="${c.number}"><td>${c.number}</td>${['name', 'width', 'clearance', 'drill'].map(k => `<td><input data-k="${k}" value="${esc(c[k])}"></td>`).join('')}</tr>`).join('')}</table>
    <div class="buttons"><button class="btn" data-act="close">Cancel</button><button class="btn primary" id="classok">Apply</button></div>`);
  $('#modalcard').classList.add('wide');
  $('#classok').onclick = async () => {
    const out = [...document.querySelectorAll('[data-row]')].map(tr => {
      const v = k => tr.querySelector(`[data-k="${k}"]`).value;
      return { number: +tr.dataset.row, name: v('name'), width: +v('width') || 0, clearance: +v('clearance') || 0, drill: +v('drill') || 0 };
    }).concat(list.filter(c => c.number > 7));
    try { await call('set_classes', { list: out }); closeModal(); await refresh(); } catch (e) { toast(String(e), true); }
  };
}

async function layerDialog() {
  if (!S.state[S.view]) return;
  const colors = await call('colors');
  const layers = [...painter.layers.values()].sort((a, b) => a.n - b.n);
  const free = () => { let n = 100; while (painter.layers.has(n)) n++; return n; };
  let color = 7;
  modal(`<h2>Layers</h2><div class="muted">Add a layer of your own (100 and up), or choose one to rename or recolour.</div>
    <label class="field"><span>Layer</span><select id="layerpick"><option value="new">New layer</option>${layers.map(l => `<option value="${l.n}">${l.n} ${esc(l.name)}</option>`).join('')}</select></label>
    <div class="grid2"><label class="field"><span>Number</span><input id="layern" value="${free()}"></label><label class="field"><span>Name</span><input id="layername" value="MyLayer"></label></div>
    <div class="colors">${colors.map((c, i) => `<button data-color="${i}" style="background:${c}"></button>`).join('')}</div>
    <div class="buttons"><button class="btn" data-act="close">Cancel</button><button class="btn primary" id="layerok">Save layer</button></div>`);
  const mark = () => document.querySelectorAll('[data-color]').forEach(b => b.classList.toggle('on', +b.dataset.color === color));
  mark();
  $('.colors').onclick = e => { const b = e.target.closest('[data-color]'); if (b) { color = +b.dataset.color; mark(); } };
  $('#layerpick').onchange = e => {
    const l = painter.layers.get(+e.target.value);
    $('#layern').value = l ? l.n : free();
    $('#layername').value = l ? l.name : 'MyLayer';
    if (l) { color = Math.max(0, colors.indexOf(l.color)); mark(); }
  };
  $('#layerok').onclick = async () => {
    try {
      await call('set_layer', { n: +$('#layern').value, name: $('#layername').value, color });
      closeModal();
      await refresh();
    } catch (e) { toast(String(e), true); }
  };
}

// ---------- actions ----------

const guardLibrary = then => S.state.lib?.dirty ? confirmBox('Discard unsaved library changes?', 'Discard', then) : then();

Object.assign(actions, {
  openfile: async () => {
    const p = await invoke('pick_path', { kind: 'open', name: '' });
    if (p) (p.toLowerCase().endsWith('.lbr') ? guardLibrary : guard)(() => openDesign(p));
  },
  more: () => {
    const r = document.querySelector('[data-act="more"]').getBoundingClientRect();
    const items = [];
    if (S.view !== 'lib') {
      items.push(['Print to PDF…', printDialog], ['Parts, net and pin lists…', listsDialog], null,
        ['Design rules…', rulesDialog], ['Net classes…', classesDialog]);
    }
    items.push(['Layers…', layerDialog], null, ['Run commands or a script…', scriptDialog]);
    if (S.view !== 'lib') {
      items.push(['Update parts from libraries', async () => {
        const r = await act('update_libs');
        if (r) toast(r.changed ? `Updated ${r.changed} library entries.` : `Nothing to update (${r.found} of ${r.used} libraries found).`);
      }]);
      items.push(['Join straight wire pieces', async () => {
        const n = await act('optimize');
        if (n !== null) toast(n === true || !n ? 'Nothing to join.' : `Joined ${n} pieces.`);
      }]);
    }
    showMenu(r.right - 240, r.bottom + 6, extraMore(items));
  },
  layersetup: layerDialog,
  miterround: () => { S.opts.round = !S.opts.round; renderOptions(); },
  copyit: () => clipboard('copy'),
  cutit: () => clipboard('cut'),
  smashit: () => S.info && act('smash', { ids: [S.info.id] }),
  showit: () => S.info?.part && showName(S.info.part),
  addattr: () => {
    if (!S.info?.part) return toast('Select a part first.', true);
    const id = S.info.id;
    ask('Add an attribute', [{ key: 'name', label: 'Name', value: 'MPN' }, { key: 'value', label: 'Value', value: '' }],
      v => act('attribute', { id, name: v.name, value: v.value }), 'Add');
  },
  replace: () => {
    if (S.info?.tag !== 'instance') return;
    const { id, part } = S.info;
    openPicker('', { title: `Replace ${part}`, button: 'Replace', run: (e, device) => act('replace', { id, lib: e.lib, deviceset: e.deviceset, device }) });
  },
});

document.addEventListener('click', async e => {
  const t = e.target.closest('[data-gate],[data-align],[data-delattr],[data-goto]');
  if (!t) return;
  const d = t.dataset;
  if (d.gate !== undefined) invokeGate(S.info.part, d.gate);
  else if (d.align) await act('align', { ids: [...S.selected], how: d.align });
  else if (d.delattr !== undefined) await act('attribute', { id: [...S.selected][0], name: d.delattr, value: null });
  else if (d.goto) { const [kind, i] = d.goto.split(':'); await goTo(kind, +i); }
});
