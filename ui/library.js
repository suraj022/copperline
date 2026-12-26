// The library editor: the list of devices, symbols and footprints, and the
// window that ties a symbol's pins to a footprint's pads.
'use strict';

async function enterLibrary() {
  cancel(false);
  S.screen = 'edit';
  S.view = 'lib';
  S.tab = 'design';
  S.tool = 'select';
  S.selected.clear();
  S.info = null;
  await refresh(true);
}

function libraryPanel(el) {
  const lib = S.state.lib;
  if (!lib) {
    el.innerHTML = '<div class="stack"><button class="btn primary" data-act="libmine">Open my parts</button><button class="btn" data-act="libopen">Open a library…</button><button class="btn" data-act="libnew">New library</button></div>';
    return;
  }
  const row = (kind, name, detail, on) => `<div class="browse ${on ? 'on' : ''}" data-kind="${kind}" data-name="${esc(name)}"><b>${esc(name)}</b><small>${esc(detail)}</small>
    <span class="rowtools"><button data-rename title="Rename">✎</button><button data-remove title="Delete">×</button></span></div>`;
  const section = (title, action, rows) => `<div class="section">${title}<button data-act="${action}" title="New">+</button></div>${rows || '<div class="muted">None yet.</div>'}`;
  const [kind, current] = lib.target;
  const c = lib.contents;
  el.innerHTML = `<h3>${esc(lib.name)}${lib.dirty ? ' •' : ''}</h3>
    <div class="row"><button class="btn wide" data-act="libopen">Open…</button><button class="btn wide" data-act="libnew">New</button><button class="btn wide" data-act="save">Save</button></div>`
    + section('Devices', 'newdevice', c.devicesets.map(d => row('devicesets', d.name, d.packages.join(', ') || 'no footprint', false)).join(''))
    + section('Symbols', 'newsymbol', c.symbols.map(n => row('symbols', n, '', kind === 'symbols' && n === current)).join(''))
    + section('Footprints', 'newpackage', c.packages.map(n => row('packages', n, '', kind === 'packages' && n === current)).join(''))
    + '<div style="height:14px"></div><button class="btn wide" data-act="libcopy">Copy a part from another library…</button>';
}

async function openCanvas(container, name) {
  await call('lib_canvas', { container, name });
  S.selected.clear();
  S.info = null;
  await refresh(true);
}

function newThing(kind, title, note) {
  if (!S.state.lib) return;
  ask(title, [{ key: 'name', label: 'Name', value: '' }], async v => {
    const name = await act('lib_add', { kind, name: v.name });
    if (name === null) return;
    S.selected.clear();
    await refresh(true);
    if (kind === 'devicesets') deviceEditor(name);
  }, 'Create', note);
}

async function deviceEditor(name) {
  let model;
  try { model = await call('device_get', { name }); } catch (e) { return toast(String(e), true); }
  if (!model.gates.length && model.symbols.length) model.gates.push({ name: 'G$1', symbol: model.symbols[0].name, addlevel: 'next', swaplevel: 0 });
  if (!model.devices.length) model.devices.push({ name: '', package: '', connects: {}, technologies: '' });
  let at = 0;
  const pinsOf = symbol => model.symbols.find(s => s.name === symbol)?.pins ?? [];
  const padsOf = pkg => model.packages.find(p => p.name === pkg)?.pads ?? [];
  const options = (list, value) => list.map(o => `<option value="${esc(o)}" ${o === value ? 'selected' : ''}>${esc(o)}</option>`).join('');

  const render = () => {
    const v = model.devices[at];
    const keys = model.gates.flatMap(g => pinsOf(g.symbol).map(pin => [g.name, pin]));
    const left = keys.filter(([g, p]) => !v.connects[`${g} ${p}`]).length;
    const scrolled = $('#devicebody')?.scrollTop ?? 0;
    modal(`<h2>Device ${esc(model.name)}</h2><div class="scroll" id="devicebody"><div class="device"><div>
      <div class="grid2"><label class="field"><span>Name prefix on drawings</span><input data-m="prefix" value="${esc(model.prefix)}"></label>
      <label class="check"><input type="checkbox" data-m="uservalue" ${model.uservalue ? 'checked' : ''}>The person types the value</label></div>
      <label class="field"><span>Description</span><textarea data-m="description" rows="2">${esc(model.description)}</textarea></label>
      <h4>Gates (symbols)</h4>
      <table class="form"><tr><th>Name</th><th>Symbol</th><th>Added</th><th>Swap</th><th></th></tr>
      ${model.gates.map((g, i) => `<tr><td><input data-g="${i}" data-k="name" value="${esc(g.name)}"></td><td><select data-g="${i}" data-k="symbol">${options(model.symbols.map(s => s.name), g.symbol)}</select></td>
        <td><select data-g="${i}" data-k="addlevel">${options(['next', 'must', 'always', 'can', 'request'], g.addlevel)}</select></td><td><input data-g="${i}" data-k="swaplevel" value="${g.swaplevel}" size="2"></td><td><button data-dropgate="${i}">×</button></td></tr>`).join('')}</table>
      <button class="btn" data-addgate>Add a gate</button>
      </div><div>
      <h4>Variants (footprints)</h4>
      <div class="row"><select data-variant>${model.devices.map((d, i) => `<option value="${i}" ${i === at ? 'selected' : ''}>${esc(d.name || '(standard)')}${d.package ? ' — ' + esc(d.package) : ''}</option>`).join('')}</select>
        <button class="btn" data-addvariant>Add</button><button class="btn" data-dropvariant ${model.devices.length < 2 ? 'disabled' : ''}>Remove</button></div>
      <div class="grid2" style="margin-top:8px"><label class="field"><span>Variant name</span><input data-v="name" value="${esc(v.name)}"></label>
      <label class="field"><span>Footprint</span><select data-v="package"><option value="">none</option>${options(model.packages.map(p => p.name), v.package)}</select></label></div>
      <label class="field"><span>Technologies (optional, space separated)</span><input data-v="technologies" value="${esc(v.technologies)}"></label>
      ${v.package ? `<h4>Which pad each pin uses${left ? ` · ${left} not connected` : ' · all connected'}</h4>
        <button class="btn" data-auto>Connect automatically</button>
        <datalist id="pads">${padsOf(v.package).map(p => `<option value="${esc(p)}">`).join('')}</datalist>
        <table class="form"><tr><th>Gate</th><th>Pin</th><th>Pad</th></tr>${keys.map(([g, p]) => `<tr><td>${esc(g)}</td><td>${esc(p)}</td><td><input list="pads" data-pin="${esc(`${g} ${p}`)}" value="${esc(v.connects[`${g} ${p}`] ?? '')}"></td></tr>`).join('')}</table>`
    : '<div class="muted">Choose a footprint to connect its pads.</div>'}
      </div></div></div>
      <div class="buttons"><button class="btn" data-act="close">Cancel</button><button class="btn primary" data-devicesave>Save device</button></div>`, true);
    $('#devicebody').scrollTop = scrolled;

    const card = $('#modalcard');
    card.oninput = e => {
      const d = e.target.dataset, value = e.target.value;
      if (d.m) model[d.m] = d.m === 'uservalue' ? e.target.checked : value;
      if (d.g !== undefined) model.gates[+d.g][d.k] = d.k === 'swaplevel' ? +value || 0 : value;
      if (d.v) v[d.v] = value;
      if (d.pin !== undefined) v.connects[d.pin] = value.trim();
    };
    card.onchange = e => {
      const d = e.target.dataset;
      if (d.variant !== undefined) { at = +e.target.value; render(); }
      else if (d.k === 'symbol' || d.k === 'name' || d.v === 'package' || d.v === 'name') render();
    };
    card.onclick = async e => {
      const d = e.target.closest('button')?.dataset;
      if (!d) return;
      if (d.addgate !== undefined) {
        const n = model.gates.length;
        model.gates.push({ name: n ? String.fromCharCode(65 + n) : 'G$1', symbol: model.symbols[0]?.name ?? '', addlevel: 'next', swaplevel: 0 });
      } else if (d.dropgate !== undefined) model.gates.splice(+d.dropgate, 1);
      else if (d.addvariant !== undefined) { model.devices.push({ name: `V${model.devices.length + 1}`, package: '', connects: {}, technologies: '' }); at = model.devices.length - 1; }
      else if (d.dropvariant !== undefined) { model.devices.splice(at, 1); at = 0; }
      else if (d.auto !== undefined) {
        // Same names first, then the rest in order.
        const free = padsOf(v.package);
        const used = new Set();
        v.connects = {};
        for (const [g, p] of keys) {
          const hit = free.find(x => !used.has(x) && x.toUpperCase() === p.split('@')[0].toUpperCase());
          if (hit) { v.connects[`${g} ${p}`] = hit; used.add(hit); }
        }
        for (const [g, p] of keys) {
          if (v.connects[`${g} ${p}`]) continue;
          const next = free.find(x => !used.has(x));
          if (next) { v.connects[`${g} ${p}`] = next; used.add(next); }
        }
      } else if (d.devicesave !== undefined) {
        try {
          await call('device_set', { name, spec: model });
          closeModal();
          await refresh();
          toast(`${name} saved in the library. Press Save to write the file.`);
        } catch (err) { toast(String(err), true); }
        return;
      } else return;
      render();
    };
  };
  render();
}

Object.assign(actions, {
  libmine: () => {
    if (S.state.lib) return enterLibrary();
    return call('lib_mine').then(enterLibrary).catch(e => toast(String(e), true));
  },
  showlibrary: () => { S.tab = 'design'; renderPanel(); },
  libnew: () => guardLibrary(async () => { await call('lib_new'); await enterLibrary(); }),
  libopen: () => guardLibrary(async () => {
    const path = await invoke('pick_path', { kind: 'library', name: '' });
    if (path) await openDesign(path);
  }),
  newsymbol: () => newThing('symbols', 'New symbol', 'The drawing of a part as it appears on a schematic.'),
  newpackage: () => newThing('packages', 'New footprint', 'The copper pads and outline that go on the board.'),
  newdevice: () => newThing('devicesets', 'New device', 'A device joins symbols to footprints. Draw those first.'),
  libcopy: () => openPicker('', {
    title: 'Copy a part into this library', button: 'Copy',
    run: async e => { if (await act('lib_copy', { lib: e.lib, deviceset: e.deviceset }) !== null) toast(`${e.deviceset} copied.`); },
  }),
});

$('#panel').addEventListener('click', async e => {
  const rowEl = e.target.closest('[data-kind]');
  if (!rowEl) return;
  const { kind, name } = rowEl.dataset;
  if (e.target.closest('[data-rename]')) {
    ask(`Rename ${name}`, [{ key: 'to', label: 'New name', value: name }], v => act('lib_rename', { kind, from: name, to: v.to }), 'Rename');
  } else if (e.target.closest('[data-remove]')) {
    confirmBox(`Delete ${name} from the library?`, 'Delete', () => act('lib_remove', { kind, name }));
  } else if (kind === 'devicesets') deviceEditor(name);
  else await openCanvas(kind, name);
});
