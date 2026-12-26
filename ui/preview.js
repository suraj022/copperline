// The manufacturing preview: the board as it would come back from the factory.
// Laminate, then copper, solder mask with its openings, silkscreen and holes.
// Drawing all of that takes a while on a large board, so it is drawn once into
// a picture; panning and zooming move the picture, and it is redrawn sharp when
// the view comes to rest.

const PREVIEW_COLOURS = {
  soldermaskcolor: ['Solder mask', [['Green', '#008000'], ['Red', '#a01414'], ['Blue', '#00007f'], ['Black', '#282828'], ['White', '#e6e6e6'], ['Yellow', '#c8a400'], ['Purple', '#46146e']]],
  silkscreencolor: ['Lettering', [['White', '#fefefe'], ['Black', '#141414']]],
  coppercolor: ['Pad finish', [['Gold', '#ffbf00'], ['Silver', '#c8ccd2']]],
};
// What the original's example boards store.
const PREVIEW_DEFAULTS = { soldermaskcolor: '#008000', silkscreencolor: '#fefefe', coppercolor: '#ffbf00', substratecolor: '#786e46', backgroundcolor: '#282828' };

const PV = {
  data: null, side: 'top', view: { x: 0, y: 0, k: 4 }, drag: null,
  models: {}, buffers: {},
  // The finished picture and the view it was drawn for.
  sheet: document.createElement('canvas'), shown: null, frame: 0, settle: 0,
};

const previewColour = name => {
  const stored = PV.data?.colors[name];
  return stored && /^0x[0-9a-f]{8}$/i.test(stored) ? `#${stored.slice(4).toLowerCase()}` : PREVIEW_DEFAULTS[name];
};

async function openPreview() {
  if (!S.state.brd) { toast('There is no board to preview yet.', true); return; }
  try { PV.data = await call('board_preview'); } catch (e) { toast(String(e), true); return; }
  cancel();
  closeView3d();
  PV.side = 'top';
  previewForget();
  PV.shown = null;
  $('#preview').classList.remove('hidden');
  previewControls();
  previewFit();
}

// Drops the built sides, and what the graphics chip holds of them.
function previewForget() {
  for (const model of Object.values(PV.models)) for (const set of Object.values(model.meshes || {})) graphics.free(set);
  PV.models = {};
}

function closePreview() {
  $('#preview').classList.add('hidden');
  clearTimeout(PV.settle);
  PV.data = PV.shown = null;
  previewForget();
  PV.buffers = {};
  PV.sheet.width = PV.sheet.height = 0;
}

function previewControls() {
  const [x0, y0, x1, y1] = PV.data.bounds;
  const pick = (name, [label, list]) => {
    const now = previewColour(name);
    const all = list.some(c => c[1] === now) ? list : [...list, ['From the file', now]];
    return `<label>${label} <select data-colour="${name}">${all.map(c => `<option value="${c[1]}" ${c[1] === now ? 'selected' : ''}>${c[0]}</option>`).join('')}</select></label>`;
  };
  $('#pvbar').innerHTML = `<div class="seg">${['top', 'bottom'].map(s => `<button data-side="${s}" class="${PV.side === s ? 'on' : ''}">${s === 'top' ? 'Top' : 'Bottom'}</button>`).join('')}</div>`
    + Object.entries(PREVIEW_COLOURS).map(([k, v]) => pick(k, v)).join('')
    + `<span class="muted">${(x1 - x0).toFixed(1)} × ${(y1 - y0).toFixed(1)} mm · ${PV.data.holes.length} holes</span>`
    + (PV.data.closed ? '' : '<span class="warn">The board outline is not closed</span>')
    + '<span class="spacer"></span><button class="btn" data-pv="fit">Fit</button><button class="btn" data-pv="save">Save picture…</button><button class="btn primary" data-pv="close">Back to the board</button>';
}

function previewFit() {
  const r = $('#pvcanvas').getBoundingClientRect(), [x0, y0, x1, y1] = PV.data.bounds;
  PV.view = { x: (x0 + x1) / 2, y: (y0 + y1) / 2, k: Math.min((r.width - 60) / Math.max(x1 - x0, 1), (r.height - 60) / Math.max(y1 - y0, 1)) };
  previewPaint();
}

// Zooms about a point of the window, keeping what is under it in place.
function previewZoom(cx, cy, factor) {
  const r = $('#pvcanvas').getBoundingClientRect(), v = PV.view;
  const px = cx - r.left - r.width / 2, py = cy - r.top - r.height / 2;
  const flip = PV.side === 'bottom' ? -1 : 1;
  const k = Math.min(400, Math.max(0.5, v.k * factor));
  v.x += flip * (px / v.k - px / k);
  v.y -= py / v.k - py / k;
  v.k = k;
  previewMoved();
}

// At most one quick picture for each screen frame.
function previewMoved() {
  if (!PV.frame) PV.frame = requestAnimationFrame(() => { PV.frame = 0; previewPaint(true); });
}

// The paths of one side, built the first time it is looked at.
function previewModel(name) {
  if (PV.models[name]) return PV.models[name];
  const d = PV.data, side = d[name];
  const of = prims => batch(prims.filter(p => p.k !== 'h').map(p => [p.w, p.p, p.k === 'p']));
  const board = new Path2D(), holes = new Path2D();
  for (const loop of d.outline) addPath(board, loop, true);
  for (const [x, y, size] of d.holes) {
    holes.moveTo(x + size / 2, y);
    holes.arc(x, y, size / 2, 0, Math.PI * 2);
  }
  return PV.models[name] = { board, holes, outline: d.outline, drills: d.holes, pours: side.pours, copper: of(side.copper), mask: of(side.mask), silk: of(side.silk), milling: of(d.milling) };
}

// The same picture as `previewRender` paints, drawn by the graphics chip.
function previewOnChip(w, h, dpr) {
  const v = PV.view, k = v.k * dpr, flip = PV.side === 'bottom' ? -1 : 1;
  const m = previewModel(PV.side), background = rgbOf(previewColour('backgroundcolor'));
  const make = shapes => graphics.mesh(shapes);
  const mesh = m.meshes ||= {
    board: make(m.outline.map(loop => [0, loop, true])),
    edge: make(m.outline.map(loop => [0, [...loop, loop[0], loop[1]], false])),
    holes: make(m.drills.map(([x, y, size]) => [size, [x, y], false])),
    copper: make(m.copper.shapes), mask: make(m.mask.shapes), silk: make(m.silk.shapes), milling: make(m.milling.shapes),
    ...Object.fromEntries(m.pours.map((pour, i) => [`pour${i}`, make((pour.rings || []).map(ring => [0, ring, true]))])),
  };
  const metal = rgbOf(previewColour('coppercolor')), ink = rgbOf(previewColour('silkscreencolor'));
  graphics.begin(w, h, [flip * k, -k], [w / 2 - flip * k * v.x, h / 2 + k * v.y], background);
  graphics.markOdd(mesh.board, 0x80);
  graphics.clip(0x80, 0x80);
  graphics.cover(rgbOf(previewColour('substratecolor')));
  m.pours.forEach((_, i) => graphics.fill(mesh[`pour${i}`], metal));
  graphics.fill(mesh.copper, metal);
  graphics.stroke(mesh.copper, metal, 1, 0.1);
  // Mask everywhere but the openings; lettering is left off those too.
  graphics.mark(mesh.mask, 0x40);
  graphics.clip(0x80, 0xc0);
  graphics.cover(rgbOf(previewColour('soldermaskcolor')), 0.8);
  graphics.fill(mesh.silk, ink);
  graphics.stroke(mesh.silk, ink, 1, 0.1);
  graphics.clip(0, 0);
  graphics.fill(mesh.milling, background);
  graphics.stroke(mesh.milling, background, 1, 0.2);
  graphics.stroke(mesh.holes, background);
  graphics.stroke(mesh.edge, [1, 1, 1], 0.35, 1 / v.k);
}

// Shows the board. Without the graphics chip, the last picture is shifted and
// scaled while it moves.
function previewPaint(moving) {
  if (!PV.data) return;
  const screen = $('#pvcanvas'), r = screen.getBoundingClientRect(), dpr = window.devicePixelRatio || 1;
  const w = Math.round(r.width * dpr), h = Math.round(r.height * dpr);
  if (screen.width !== w || screen.height !== h) { screen.width = w; screen.height = h; }
  const v = PV.view;
  clearTimeout(PV.settle);
  if (graphics && !graphics.lost) {
    previewOnChip(w, h, dpr);
    screen.getContext('2d').drawImage(graphics.canvas, 0, 0);
    return;
  }
  if (moving !== true || !PV.shown || PV.sheet.width !== w || PV.sheet.height !== h) previewRender(w, h, dpr);
  const from = PV.shown, scale = v.k / from.k, flip = PV.side === 'bottom' ? -1 : 1;
  const ctx = screen.getContext('2d');
  ctx.fillStyle = previewColour('backgroundcolor');
  ctx.fillRect(0, 0, w, h);
  const dx = flip * (from.x - v.x) * v.k * dpr + w / 2 * (1 - scale);
  const dy = (v.y - from.y) * v.k * dpr + h / 2 * (1 - scale);
  ctx.drawImage(PV.sheet, dx, dy, w * scale, h * scale);
  if (from.x !== v.x || from.y !== v.y || from.k !== v.k) PV.settle = setTimeout(() => previewPaint(), 160);
}

function previewRender(w, h, dpr) {
  const v = PV.view, k = v.k * dpr, flip = PV.side === 'bottom' ? -1 : 1;
  const world = ctx => ctx.setTransform(flip * k, 0, 0, -k, w / 2 - flip * k * v.x, h / 2 + k * v.y);
  const sized = c => {
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
    const ctx = c.getContext('2d');
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalCompositeOperation = 'source-over';
    ctx.lineJoin = ctx.lineCap = 'round';
    return ctx;
  };
  // A spare drawing surface, cleared, in board coordinates.
  const layer = name => {
    const c = PV.buffers[name] ||= document.createElement('canvas');
    const ctx = sized(c);
    ctx.clearRect(0, 0, w, h);
    world(ctx);
    return [c, ctx];
  };
  const stamp = (ctx, source, alpha = 1) => {
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = alpha;
    ctx.drawImage(source, 0, 0);
    ctx.restore();
  };
  const paint = (ctx, shapes, colour, thinnest) => {
    ctx.fillStyle = ctx.strokeStyle = colour;
    paintBatch(ctx, shapes, thinnest);
  };

  const m = previewModel(PV.side), background = previewColour('backgroundcolor');
  const ctx = sized(PV.sheet);
  ctx.fillStyle = background;
  ctx.fillRect(0, 0, w, h);
  world(ctx);
  ctx.save();
  ctx.clip(m.board, 'evenodd');
  ctx.fillStyle = previewColour('substratecolor');
  ctx.fill(m.board, 'evenodd');

  const [copper, cu] = layer('copper');
  const metal = previewColour('coppercolor');
  if (m.pours.length) {
    // Each poured area is cut out on its own surface, only where it lies.
    const [one, c] = layer('pour');
    for (const pour of m.pours) {
      const [x0, y0, x1, y1] = pourPaths(pour).box;
      const xs = [w / 2 + flip * k * (x0 - v.x), w / 2 + flip * k * (x1 - v.x)];
      const left = Math.max(0, Math.floor(Math.min(...xs))), right = Math.min(w, Math.ceil(Math.max(...xs)));
      const top = Math.max(0, Math.floor(h / 2 - k * (y1 - v.y))), bottom = Math.min(h, Math.ceil(h / 2 - k * (y0 - v.y)));
      if (right <= left || bottom <= top) continue;
      c.save();
      c.setTransform(1, 0, 0, 1, 0, 0);
      c.beginPath();
      c.rect(left, top, right - left, bottom - top);
      c.clip();
      c.clearRect(left, top, right - left, bottom - top);
      world(c);
      paintPour(c, pour, metal);
      c.restore();
      cu.save();
      cu.setTransform(1, 0, 0, 1, 0, 0);
      cu.drawImage(one, left, top, right - left, bottom - top, left, top, right - left, bottom - top);
      cu.restore();
    }
  }
  paint(cu, m.copper, metal, 0.1);
  stamp(ctx, copper);

  // The mask lets the copper beneath show faintly, except where it is open.
  const [mask, ms] = layer('mask');
  ms.fillStyle = previewColour('soldermaskcolor');
  ms.fill(m.board, 'evenodd');
  ms.globalCompositeOperation = 'destination-out';
  paint(ms, m.mask, '#000', 0);
  stamp(ctx, mask, 0.8);

  // Lettering is left off bare pads.
  const [silk, s] = layer('silk');
  paint(s, m.silk, previewColour('silkscreencolor'), 0.1);
  s.globalCompositeOperation = 'destination-out';
  paint(s, m.mask, '#000', 0);
  stamp(ctx, silk);
  ctx.restore();

  paint(ctx, m.milling, background, 0.2);
  ctx.fillStyle = background;
  ctx.fill(m.holes);
  ctx.strokeStyle = 'rgba(255,255,255,.35)';
  ctx.lineWidth = 1 / v.k;
  ctx.stroke(m.board);
  PV.shown = { x: v.x, y: v.y, k: v.k };
}

async function previewSave() {
  const path = await invoke('pick_path', { kind: 'image', name: `${S.state.name}-preview-${PV.side}.png` });
  if (!path) return;
  previewPaint();
  try {
    await invoke('write_image', { path, data: $('#pvcanvas').toDataURL('image/png').split(',')[1] });
    toast('Picture saved.');
  } catch (e) { toast(String(e), true); }
}

$('#pvbar').addEventListener('click', e => {
  const d = e.target.closest('[data-side],[data-pv]')?.dataset;
  if (!d) return;
  if (d.side) { PV.side = d.side; previewControls(); previewPaint(); }
  else if (d.pv === 'fit') previewFit();
  else if (d.pv === 'save') previewSave();
  else closePreview();
});

$('#pvbar').addEventListener('change', async e => {
  const name = e.target.dataset.colour;
  if (!name) return;
  try {
    await call('preview_color', { name, color: e.target.value });
    PV.data.colors[name] = `0xFF${e.target.value.slice(1)}`;
    previewPaint();
    S.state = await invoke('call', { cmd: 'state', args: {} });
    renderChrome();
  } catch (err) { toast(String(err), true); }
});

$('#pvcanvas').addEventListener('wheel', e => {
  e.preventDefault();
  previewZoom(e.clientX, e.clientY, wheelFactor(e));
}, { passive: false });
$('#pvcanvas').addEventListener('pointerdown', e => {
  PV.drag = [e.clientX, e.clientY];
  try { e.target.setPointerCapture(e.pointerId); } catch { /* no live pointer */ }
});
$('#pvcanvas').addEventListener('pointermove', e => {
  if (!PV.drag) return;
  const flip = PV.side === 'bottom' ? -1 : 1;
  PV.view.x -= flip * (e.clientX - PV.drag[0]) / PV.view.k;
  PV.view.y += (e.clientY - PV.drag[1]) / PV.view.k;
  PV.drag = [e.clientX, e.clientY];
  previewMoved();
});
$('#pvcanvas').addEventListener('pointerup', () => { PV.drag = null; });
window.addEventListener('resize', () => previewPaint());
