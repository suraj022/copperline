// Dragging traces and polygon sides, corner handles, and the helpers used
// while routing by hand. Uses the helpers in app.js.
'use strict';

// ---------- dragging ----------

// A grab: what is held (ids), where the pointer took hold, and how.
const grab = (at, from, how = {}) => ({ ids: [...S.selected], at: at.slice(), from: from.slice(), arc: !!how.arc, whole: !!how.whole, mode: how.mode });

function dragArgs(g) {
  return { ids: g.ids, at: g.at, from: g.from, to: S.snap.slice(), tol: tolerance(), mode: g.mode || S.opts.moveMode, arc: g.arc, whole: g.whole };
}

const dragMoved = g => g.arc || Math.hypot(S.snap[0] - g.from[0], S.snap[1] - g.from[1]) > 1e-6;

// Asks what the drag would look like, one question at a time.
let asking = false;
async function previewDrag() {
  const g = S.drag?.moving ? S.drag : S.carry;
  if (!g?.ids || S.view === 'lib' && g.ids.length !== 1) return;
  const want = `${S.snap}|${S.opts.moveMode}`;
  if (asking || g.asked === want) return;
  asking = true;
  g.asked = want;
  const shown = await call('drag', { ...dragArgs(g), preview: true }).catch(() => null);
  asking = false;
  if (S.drag === g || S.carry === g) {
    g.preview = shown;
    draw();
    previewDrag();
  }
}

async function dropDrag(g) {
  if (!dragMoved(g)) return draw();
  await act('drag', dragArgs(g));
  await reselect();
}

// The edit may have changed what the panel shows.
async function reselect() {
  if (S.selected.size !== 1) return;
  const id = [...S.selected][0];
  S.info = await call('info', { id }).catch(() => null);
  if (!S.info) S.selected.clear();
  renderPanel();
  draw();
}

function paintPreview(ctx, p, preview, accent) {
  const px = 1 / p.view.k;
  for (const s of preview.shapes) {
    if (!p.visible(s.l)) continue;
    ctx.strokeStyle = p.color(s.l);
    ctx.lineWidth = Math.max(s.w, 1.5 * px);
    ctx.beginPath();
    for (let i = 0; i < s.p.length; i += 2) i ? ctx.lineTo(s.p[i], s.p[i + 1]) : ctx.moveTo(s.p[i], s.p[i + 1]);
    ctx.stroke();
    // A thin line down the middle marks what would change.
    ctx.strokeStyle = accent;
    ctx.lineWidth = 1.2 * px;
    ctx.stroke();
    for (const c of s.corners || []) handle(ctx, p, c, accent);
  }
}

// ---------- corner handles ----------

function handle(ctx, p, at, color) {
  const r = 4 / p.view.k;
  ctx.fillStyle = color;
  ctx.strokeStyle = '#fff';
  ctx.lineWidth = 1 / p.view.k;
  ctx.fillRect(at[0] - r, at[1] - r, 2 * r, 2 * r);
  ctx.strokeRect(at[0] - r, at[1] - r, 2 * r, 2 * r);
}

const heldPolygon = () => S.selected.size === 1 && S.info?.tag === 'polygon' && S.selected.has(S.info.id) ? S.info : null;

function paintHandles(ctx, p, accent) {
  if (S.drag?.moving || S.carry) return;
  for (const c of heldPolygon()?.vertices || []) handle(ctx, p, c, accent);
}

const nearCorner = (info, at) => (info.vertices || []).some(c => Math.hypot(c[0] - at[0], c[1] - at[1]) <= tolerance());

async function addCorner(id, near, to) {
  await act('corner_add', { id, at: near, to });
  await reselect();
}

async function deleteCorner(id, near) {
  const kept = await act('corner_delete', { id, at: near, tol: tolerance() });
  if (kept === false) { S.selected.clear(); S.info = null; }
  await reselect();
  renderPanel();
}

// ---------- snapping ----------

// The pad, via or trace end the pointer is over. While a route is being laid
// only its own signal counts; copper on the current layer comes first.
function landUnder(at) {
  const reach = tolerance(), bit = 1 << (S.opts.layer - 1);
  let best = null, score = Infinity;
  for (const land of S.lands) {
    const [x, y, hw, hh, layers, signal] = land;
    if (S.route && signal !== S.route.signal) continue;
    const dx = Math.abs(at[0] - x), dy = Math.abs(at[1] - y);
    // Anywhere on a pad counts; a trace end needs the pointer close by.
    if (hw ? dx > hw + reach / 2 || dy > hh + reach / 2 : Math.hypot(dx, dy) > reach) continue;
    const d = Math.hypot(dx, dy) + (layers & bit ? 0 : 1000) + (hw ? 0 : reach);
    if (d < score) { best = land; score = d; }
  }
  return best;
}

function paintLand(ctx, p, [x, y, hw, hh], color) {
  const px = 1 / p.view.k;
  ctx.strokeStyle = color;
  ctx.lineWidth = 2 * px;
  ctx.beginPath();
  ctx.arc(x, y, Math.max(Math.min(hw, hh), 5 * px), 0, 7);
  ctx.stroke();
}

// ---------- routing ----------

// Starts a route on whatever was hit, with its net class's sizes if it has them.
function startRoute(hit) {
  S.opts.layer = hit.layer;
  const before = { width: S.opts.width, drill: S.opts.drill };
  if (hit.width > 0) S.opts.width = hit.width;
  if (hit.drill > 0) S.opts.drill = hit.drill;
  S.route = { signal: hit.signal, start: hit.at, last: hit.at, layer: hit.layer, segs: [], vias: [], undo: [], before };
  message(`Routing ${hit.signal} · Enter completes · Backspace steps back · Space changes layer · Esc cancels`);
  renderOptions();
  draw();
}

function endRoute() {
  const r = S.route;
  S.route = null;
  if (r) Object.assign(S.opts, r.before);
  renderOptions();
  return r;
}

const routeQuestion = (r, to) => ({ signal: r.signal, from: r.last, to, layer: r.layer, width: S.opts.width, drill: S.opts.drill, style: S.routeBend, walk: S.opts.obstacles === 'walk' });
const routeKey = q => JSON.stringify(q);

// Keeps the drawn path up to date with the pointer.
let looking = false;
async function previewRoute() {
  const r = S.route;
  if (!r || looking) return;
  const q = routeQuestion(r, S.snap.slice()), key = routeKey(q);
  if (r.path?.key === key) return;
  looking = true;
  const path = await call('route_path', q).catch(() => null);
  looking = false;
  if (S.route === r && path) {
    r.path = { ...path, key };
    draw();
    previewRoute();
  }
}

// Lays the route on to a point; false when there is no clear way there.
async function routeTo(point) {
  const r = S.route;
  const q = routeQuestion(r, point.slice());
  const path = r.path?.key === routeKey(q) ? r.path : await call('route_path', q);
  if (S.route !== r) return false;
  if (!path.clear) {
    toast('No clear way there. Route around by clicking corners, or set Obstacles to Ignore.', true);
    return false;
  }
  r.undo.push({ segs: r.segs.length, vias: r.vias.length, last: r.last, layer: r.layer });
  r.viaSize = path.via;
  for (let i = 1; i < path.pts.length; i++) {
    const a = path.pts[i - 1], b = path.pts[i];
    if (Math.hypot(b[0] - a[0], b[1] - a[1]) > 1e-6) r.segs.push([a, b, r.layer]);
  }
  r.last = path.pts[path.pts.length - 1];
  r.path = null;
  return true;
}

function routeBack() {
  const r = S.route;
  const step = r.undo.pop();
  if (!step) { endRoute(); message(''); return draw(); }
  r.segs.length = step.segs;
  r.vias.length = step.vias;
  r.last = step.last;
  r.layer = S.opts.layer = step.layer;
  r.path = r.via = null;
  renderOptions();
  draw();
  previewRoute();
}

async function finishRoute() {
  const width = S.opts.width, drill = S.opts.drill;
  const r = endRoute();
  message('');
  if (r && r.segs.length) await act('route', { signal: r.signal, segs: r.segs, vias: r.vias, width, drill, loop: S.opts.loops === 'yes' });
  else draw();
}

// Enter: run on to the other end of the airwire.
async function completeRoute() {
  const r = S.route;
  const to = await call('route_target', { signal: r.signal, start: r.start, last: r.last });
  if (S.route !== r) return;
  if (!to) return finishRoute();
  const hit = await call('signal_at', { x: to[0], y: to[1], tol: 0.01, layer: r.layer });
  if (hit && hit.layer !== r.layer) return toast('The other end is on the other side: press Space to add a via first.', true);
  if (await routeTo(to)) await finishRoute();
  else draw();
}

// Space: on to the next copper layer of the board, round to the first. While
// routing, a via goes in where the pointer is; pressing again before clicking
// only changes which layer it leads to.
let switching = false;
async function switchLayer() {
  if (switching) return;
  switching = true;
  const layers = S.copper;
  const next = layers[(layers.indexOf(S.opts.layer) + 1) % layers.length];
  const r = S.route;
  if (r && r.via && r.via.segs === r.segs.length) {
    // Back on the layer it came from, the via has nothing to do.
    if (next === r.via.from) { r.vias.pop(); r.via = null; }
    r.layer = next;
    r.path = null;
  } else if (r) {
    if (!await routeTo(S.snap)) { switching = false; return; }
    r.vias.push(r.last);
    r.via = { from: r.layer, segs: r.segs.length };
    r.layer = next;
  }
  S.opts.layer = next;
  // Copper on a hidden layer could not be seen being laid.
  if (!painter.visible(next)) await act('layer', { n: next, visible: true });
  switching = false;
  renderOptions();
  draw();
  previewRoute();
}

// A via as large as it will be made: the copper ring and the hole through it.
function paintVia(ctx, p, [x, y], size) {
  ctx.fillStyle = p.color(18);
  ctx.beginPath(); ctx.arc(x, y, size / 2, 0, 7); ctx.fill();
  ctx.fillStyle = getComputedStyle($('#canvas')).getPropertyValue('--canvas');
  ctx.beginPath(); ctx.arc(x, y, S.opts.drill / 2, 0, 7); ctx.fill();
}

function paintRoute(ctx, p) {
  const r = S.route, px = 1 / p.view.k;
  const line = (pts, color) => {
    ctx.strokeStyle = color;
    ctx.lineWidth = Math.max(S.opts.width, 1.2 * px);
    ctx.beginPath();
    pts.forEach((q, i) => i ? ctx.lineTo(q[0], q[1]) : ctx.moveTo(q[0], q[1]));
    ctx.stroke();
  };
  ctx.globalAlpha = 0.8;
  for (const [a, b, l] of r.segs) line([a, b], p.color(l));
  if (r.path) line(r.path.pts, r.path.clear ? p.color(r.layer) : '#ff3b30');
  ctx.globalAlpha = 1;
  for (const v of r.vias) paintVia(ctx, p, v, r.viaSize);
}
