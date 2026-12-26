// The panel beside the 3D view: put a STEP file, or a model found on library.io
// or SnapEDA, on a part, take its model away, and line the model up. A change applies to every part with the same
// footprint, and is remembered for other designs.

const V3_AXES = ['X', 'Y', 'Z'];

const v3Picked = () => V3.model?.list.find(p => p.name === V3.picked);

function v3Edit(on) {
  V3.editing = on;
  $('#v3edit').classList.toggle('hidden', !on);
  v3Editor();
  v3Paint();
}

function v3Pick(name) {
  V3.picked = name || null;
  v3Editor();
  v3Paint();
}

// From the board: open the 3D view on one part.
async function editModel(name) {
  await openView3d();
  if (!V3.data) return;
  V3.picked = name;
  v3Edit(true);
}

// The part under a point of the window: of the boxes the line of sight passes
// through, the one nearest the eye, on the side of the board being looked at.
function v3PartAt(x, y) {
  const r = $('#v3canvas').getBoundingClientRect(), cam = v3Camera(r.width, r.height, 1);
  const u = (x - r.left - cam.ox) / cam.k, v = -(y - r.top - cam.oy) / cam.k;
  const from = [0, 1, 2].map(i => [...V3.centre, cam.mid][i] + cam.right[i] * u + cam.up[i] * v);
  let found = null, nearest = -Infinity;
  for (const box of v3Boxes()) {
    if (box.under !== cam.ct < 0 && Math.abs(cam.ct) > 0.1) continue;
    let enter = -Infinity, leave = Infinity;
    for (let i = 0; i < 3; i++) {
      const d = cam.near[i] || 1e-9, a = (box.low[i] - from[i]) / d, b = (box.high[i] - from[i]) / d;
      enter = Math.max(enter, Math.min(a, b));
      leave = Math.min(leave, Math.max(a, b));
    }
    if (enter <= leave && leave > nearest) { nearest = leave; found = box.name; }
  }
  return found;
}

function v3Click(x, y) {
  if (!V3.showParts) return;
  const name = v3PartAt(x, y);
  if (name && !V3.editing) { V3.picked = name; v3Edit(true); }
  else if (V3.editing) v3Pick(name);
}

function v3Editor() {
  const panel = $('#v3edit');
  if (!V3.editing || !V3.model) return;
  const part = v3Picked();
  const options = V3.model.list.map(p => `<option value="${esc(p.name)}" ${p.name === V3.picked ? 'selected' : ''}>${esc(p.name)}${p.value ? ` · ${esc(p.value)}` : ''}</option>`).join('');
  let html = `<div class="section">3D model</div><select id="v3pick"><option value="">Choose a part…</option>${options}</select>`;
  if (!part) {
    panel.innerHTML = `${html}<p class="muted">Click a part on the board, or choose it here.</p>`;
    return;
  }
  const state = {
    autodesk: 'Showing the Autodesk model.',
    file: part.library || part.snapeda ? `Showing <b>${esc(part.file)}</b> from ${part.snapeda ? 'SnapEDA' : 'library.io'}.` : `Showing your file <b>${esc(part.file)}</b>.`,
    removed: 'Model removed; shown as a plain block.',
    missing: 'Its Autodesk model is not downloaded; see “Autodesk models…”.',
    unavailable: 'Autodesk has no 3D model for this part; shown as a plain block.',
    none: 'No model yet; shown as a plain block.',
  }[part.state];
  html += `<p><b>${esc(part.name)}</b> · ${esc(part.footprint)}</p>`
    + (part.shared > 1 ? `<p class="muted">Changes apply to all ${part.shared} parts with this footprint.</p>` : '')
    + `<p class="muted">${state}</p><div class="v3buttons">`
    + `<button class="btn primary" data-model="add">${part.key ? 'Replace with a STEP file…' : 'Add a STEP file…'}</button>`
    + '<button class="btn" data-model="find">Find on library.io…</button>'
    + '<button class="btn" data-model="snapeda">Get from SnapEDA…</button>'
    + (part.key ? '<button class="btn" data-model="remove">Remove model</button>' : '')
    + (part.downloaded && part.state !== 'autodesk' ? '<button class="btn" data-model="reset">Use the Autodesk model</button>'
      : part.state === 'removed' ? '<button class="btn" data-model="reset">Undo remove</button>' : '')
    + '</div>';
  if (part.key) {
    const rows = (kind, values, step, less, more) => V3_AXES.map((axis, i) => `<div class="v3axis"><span class="muted">${axis}</span>`
      + `<button class="btn" data-nudge="${kind}" data-axis="${i}" data-by="${-step}">${less}</button>`
      + `<input type="number" step="any" data-set="${kind}" data-axis="${i}" value="${+values[i].toFixed(3)}" aria-label="${kind} ${axis}">`
      + `<button class="btn" data-nudge="${kind}" data-axis="${i}" data-by="${step}">${more}</button></div>`).join('');
    html += `<div class="section">Move (mm)</div>${rows('offset', part.offset, 0.1, '−', '+')}`
      + `<div class="section">Turn (degrees)</div>${rows('rotate', part.rotate, 90, '−90', '+90')}`
      + '<div class="v3buttons"><button class="btn" data-model="centre">Centre on footprint</button><button class="btn" data-model="zero">Reset position</button></div>'
      + '<p class="muted">You can also drag the highlighted part to slide it. − and + move 0.1 mm, or 1 mm with Shift.</p>';
  }
  panel.innerHTML = html;
}

// Shows a new position at once on every part that shares the footprint.
function v3Adjust(offset, rotate) {
  const part = v3Picked();
  if (!part) return;
  const round = v => Math.round(v * 1000) / 1000;
  for (const p of V3.model.list) {
    if (p.group !== part.group) continue;
    p.offset = offset.map(round);
    p.rotate = rotate.map(v => round(v % 360));
  }
  for (const m of V3.scene.models) if (m.part.group === part.group) m.place = v3Matrix(m.part);
  for (const input of document.querySelectorAll('#v3edit [data-set]')) input.value = +part[input.dataset.set][input.dataset.axis].toFixed(3);
  v3Moved();
}

async function v3Keep() {
  const part = v3Picked();
  if (!part) return;
  try { await call('model_adjust', { part: part.name, offset: part.offset, rotate: part.rotate }); }
  catch (e) { toast(String(e), true); }
}

// Slides the model across the board so that it follows the pointer.
function v3DragPart(dx, dy) {
  const part = v3Picked(), ct = Math.cos(V3.tilt), ca = Math.cos(V3.yaw), sa = Math.sin(V3.yaw);
  const u = dx / V3.k, v = -dy / (V3.k * ct);
  const board = [ca * u + sa * v, -sa * u + ca * v];
  // Back into the footprint's own directions.
  const along = i => part.place[4 * i] * board[0] + part.place[4 * i + 1] * board[1];
  v3Adjust([part.offset[0] + along(0), part.offset[1] + along(1), part.offset[2]], part.rotate);
}

// Puts the model's middle over the footprint's body and its underside on the
// board, keeping the way it is turned.
function v3Centre() {
  const part = v3Picked(), mesh = V3.meshes.get(part?.key);
  if (!mesh) { toast('The model is still being read, or could not be drawn.', true); return; }
  const identity = { place: v3Identity(), offset: [0, 0, 0], rotate: part.rotate };
  const [low, high] = v3Box(mesh, v3Matrix(identity));
  v3Adjust([part.centre[0] - (low[0] + high[0]) / 2, part.centre[1] - (low[1] + high[1]) / 2, -low[2]], part.rotate);
  v3Keep();
}

async function v3ModelChange(what) {
  const part = v3Picked();
  if (!part) return;
  try {
    if (what === 'add') {
      const path = await invoke('pick_path', { kind: 'stepopen', name: '' });
      if (!path) return;
      await call('model_add', { part: part.name, path });
    } else await call(`model_${what}`, { part: part.name });
  } catch (e) { toast(String(e), true); return; }
  await v3Reload();
}

$('#v3edit').addEventListener('click', e => {
  const d = e.target.closest('[data-model],[data-nudge]')?.dataset;
  if (!d) return;
  const part = v3Picked();
  if (d.nudge) {
    const values = { offset: [...part.offset], rotate: [...part.rotate] };
    values[d.nudge][d.axis] += +d.by * (d.nudge === 'offset' && e.shiftKey ? 10 : 1);
    v3Adjust(values.offset, values.rotate);
    v3Keep();
  } else if (d.model === 'centre') v3Centre();
  else if (d.model === 'zero') { v3Adjust([0, 0, 0], [0, 0, 0]); v3Keep(); }
  else if (d.model === 'find') libraryDialog();
  else if (d.model === 'snapeda') snapedaDialog();
  else v3ModelChange(d.model);
});

$('#v3edit').addEventListener('change', e => {
  if (e.target.id === 'v3pick') { v3Pick(e.target.value); return; }
  const d = e.target.dataset, part = v3Picked();
  if (!d.set || !part) return;
  const values = { offset: [...part.offset], rotate: [...part.rotate] };
  const typed = Number(e.target.value);
  if (e.target.value === '' || !Number.isFinite(typed)) { e.target.value = values[d.set][d.axis]; return; }
  values[d.set][d.axis] = typed;
  v3Adjust(values.offset, values.rotate);
  v3Keep();
});

// SnapEDA is used on its own site: the person signs in and downloads there.
function snapedaDialog() {
  const part = v3Picked();
  if (!part) return;
  modal(`<h2>Get a model from SnapEDA</h2>
    <p class="muted">For <b>${esc(part.name)}</b> · ${esc(part.footprint)}. SnapEDA opens in a window of its own. Sign in there with your SnapEDA account, open the part and download its <b>3D model (STEP)</b>: it is put on ${esc(part.name)} by itself. If signing in with Google is refused in that window, use an email sign-in. The window remembers your sign-in on this computer.</p>
    <form id="snapform" class="findbar"><input id="snapwords" value="${esc(part.value || part.footprint)}" autocomplete="off" placeholder="Part number, e.g. USB4085-GF-A"><button class="btn primary">Open SnapEDA</button></form>
    <p class="muted">What you type here is sent to SnapEDA.</p>
    <div class="buttons"><button class="btn" data-snap="browser">Use my web browser instead</button><button class="btn" data-act="close">Close</button></div>`);
  const open = async browser => {
    const words = $('#snapwords').value.trim();
    if (!words) return;
    try {
      await invoke('snapeda_open', { part: part.name, words, browser });
      closeModal();
      if (browser) toast('When you have downloaded the STEP file, add it with “Add a STEP file…”.');
    } catch (e) { toast(String(e), true); }
  };
  $('#snapform').onsubmit = e => { e.preventDefault(); open(false); };
  $('#modalcard').onclick = e => { if (e.target.closest('[data-snap]')) open(true); };
  $('#snapwords').select();
}

// Called by the program when a download in the SnapEDA window has been dealt with.
async function snapedaDone(message, bad) {
  toast(message, bad);
  if (!bad && !$('#view3d').classList.contains('hidden')) await v3Reload();
}
