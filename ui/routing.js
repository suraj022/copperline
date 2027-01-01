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

// Widths and drills picked in the bar before a route was started.
let pickedSizes = {};
const prefName = { width: 'trackWidth', drill: 'viaDrill' };

function keepForClass(classKey, sizes) {
  const all = stored('classSizes', {});
  keep('classSizes', { ...all, [classKey]: { ...all[classKey], ...sizes } });
}

// Starts a route on whatever was hit. Each size is what was just picked, else
// what was last chosen for the signal's net class, else the class's own, else
// the one for all routing.
function startRoute(hit) {
  S.opts.layer = hit.layer;
  const classKey = `${S.state.name}|${hit.class}|${hit.width}|${hit.drill}`;
  const chosen = stored('classSizes', {})[classKey] || {};
  // Which sizes the class sets; a change to one of those is the class's own.
  const classed = { width: hit.width > 0, drill: hit.drill > 0 };
  for (const k of ['width', 'drill']) {
    if (!classed[k]) { S.opts[k] = S.prefs[prefName[k]]; continue; }
    S.opts[k] = pickedSizes[k] || chosen[k] || hit[k];
    if (pickedSizes[k]) keepForClass(classKey, { [k]: pickedSizes[k] });
  }
  pickedSizes = {};
  S.route = { signal: hit.signal, start: hit.at, last: hit.at, layer: hit.layer, segs: [], vias: [], undo: [], classed, classKey };
  message(`Routing ${hit.signal} · Enter completes · Backspace steps back · Space changes layer · Esc stops and keeps what is laid`);
  renderOptions();
  draw();
  findAirwire(S.route);
}

// A width or drill chosen by hand stays chosen: for the net class that had set
// it, or otherwise for all routing from now on.
function rememberSize(k, value) {
  const r = S.route;
  if (r?.classed[k]) keepForClass(r.classKey, { [k]: value });
  else {
    if (!r && S.tool === 'route') pickedSizes[k] = value;
    setPrefs({ prefs: { [prefName[k]]: value } });
  }
  draw();
  previewRoute();
}

// ---------- the airwire of the route ----------

async function findAirwire(r) {
  const air = await call('route_air', { signal: r.signal, start: r.start, layer: r.layer }).catch(() => null);
  if (S.route === r && air) { r.air = { ...air, rest: {} }; draw(); }
}

const closestPair = (a, b) => {
  let best = [Infinity];
  for (const p of a) {
    for (const q of b) {
      const d = Math.hypot(p[0] - q[0], p[1] - q[1]);
      if (d < best[0]) best = [d, p, q];
    }
  }
  return best;
};

// The shortest set of lines joining every group.
function spanningLines(groups) {
  const out = [];
  if (groups.length < 2) return out;
  const best = groups.map(g => closestPair(groups[0], g)), done = new Set([0]);
  while (done.size < groups.length) {
    let next = -1;
    groups.forEach((g, i) => { if (!done.has(i) && (next < 0 || best[i][0] < best[next][0])) next = i; });
    done.add(next);
    out.push([best[next][1], best[next][2]]);
    groups.forEach((g, i) => {
      if (done.has(i)) return;
      const c = closestPair(groups[next], g);
      if (c[0] < best[i][0]) best[i] = c;
    });
  }
  return out;
}

// The signal's airwires as they would be with the pointer as the route's end:
// one from the pointer to the nearest piece not yet joined, and what would be
// left after getting there.
function liveAirwires(r) {
  const { groups, from, rest } = r.air, tip = S.snap;
  const touched = g => g.some(p => r.segs.some(([, b]) => Math.hypot(b[0] - p[0], b[1] - p[1]) < 1e-3));
  const joined = new Set([from, ...groups.keys()].filter(i => i === from || touched(groups[i])));
  let target = -1, nearest = null;
  groups.forEach((g, i) => {
    if (joined.has(i)) return;
    const c = closestPair([tip], g);
    if (!nearest || c[0] < nearest[0]) { nearest = c; target = i; }
  });
  if (target < 0) return [];
  joined.add(target);
  const key = [...joined].sort((a, b) => a - b).join();
  rest[key] ||= spanningLines([[...joined].flatMap(i => groups[i]), ...groups.filter((g, i) => !joined.has(i))]);
  return [[tip, nearest[2]], ...rest[key]];
}

// Drawn over the picture, which leaves the airwires out while a route is laid.
function paintAirwires(ctx, p) {
  const r = S.route;
  if (!p.visible(19)) return;
  if (r.air.scene !== p.scene) {
    const own = new Set(r.air.airwires);
    r.air.scene = p.scene;
    r.air.others = p.scene.filter(pr => pr.l === 19 && !own.has(pr.o));
  }
  p.drawPrims(ctx, r.air.others);
  p.drawPrims(ctx, liveAirwires(r).map(([a, b]) => ({ k: 'l', l: 19, w: 0, p: [a[0], a[1], b[0], b[1]] })));
}

function endRoute() {
  const r = S.route;
  S.route = null;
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

// Live DRC while routing: what is laid and what follows the pointer, against
// the rules. Asked again whenever either changes, one question at a time.
async function checkRoute() {
  const r = S.route;
  if (!r || r.checking || !S.prefs.liveDrc) return;
  const pts = r.path?.pts || [];
  const segs = r.segs.concat(pts.slice(1).map((b, i) => [pts[i], b, r.layer]));
  const vias = r.pending && pts.length ? r.vias.concat([pts[pts.length - 1]]) : r.vias;
  const q = { signal: r.signal, width: S.opts.width, drill: S.opts.drill, segs, vias };
  const key = JSON.stringify(q);
  if (r.errorsKey === key) return;
  r.checking = true;
  const found = await call('route_check', q).catch(() => null);
  r.checking = false;
  r.errorsKey = key;
  if (S.route !== r || !found) return;
  r.errors = found;
  draw();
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
  // A layer change still waiting for its via is the first thing to take back.
  if (r.pending) {
    r.pending = null;
    S.opts.layer = r.layer;
    renderOptions();
    draw();
    return previewRoute();
  }
  const step = r.undo.pop();
  if (!step) { endRoute(); message(''); return draw(); }
  r.segs.length = step.segs;
  r.vias.length = step.vias;
  r.last = step.last;
  r.layer = S.opts.layer = step.layer;
  r.path = null;
  renderOptions();
  draw();
  previewRoute();
}

async function finishRoute() {
  const width = S.opts.width, drill = S.opts.drill;
  const r = endRoute();
  message('');
  if (r && (r.segs.length || r.vias.length)) await act('route', { signal: r.signal, segs: r.segs, vias: r.vias, width, drill, loop: S.opts.loops === 'yes' });
  else draw();
}

// Enter: run on to the other end of the airwire.
async function completeRoute() {
  const r = S.route;
  // A via still waiting goes where the pointer is, and the route runs on from it.
  if (r.pending) await placeVia(S.snap.slice());
  if (S.route !== r || r.pending) return;
  const to = await call('route_target', { signal: r.signal, start: r.start, last: r.last });
  if (S.route !== r) return;
  if (!to) return finishRoute();
  const hit = await call('signal_at', { x: to[0], y: to[1], tol: 0.01, layer: r.layer });
  if (hit && hit.layer !== r.layer) return toast('The other end is on the other side: press Space, then click where the via should go.', true);
  if (await routeTo(to)) await finishRoute();
  else draw();
}

// Whether the end of the route already reaches a layer: through a via just
// placed there, or a pad or via of the signal that is on it.
function endReaches(r, layer) {
  const here = p => Math.hypot(p[0] - r.last[0], p[1] - r.last[1]) < 1e-3;
  // Trace ends have no size: only a pad or via joins one layer to another.
  return r.vias.some(here) || S.lands.some(l => l[2] > 0 && l[5] === r.signal && here(l) && l[4] & (1 << (layer - 1)));
}

const layerName = n => (n === 1 ? 'Top' : n === 16 ? 'Bottom' : `Inner ${n}`);

// Space: on to the next copper layer of the board, round to the first (or `to`,
// picked from the list). While routing, a via appears under the pointer and
// follows it until a click places it. Pressing again only changes which layer
// it leads to.
async function switchLayer(to) {
  const layers = S.copper;
  const next = to || layers[(layers.indexOf(S.opts.layer) + 1) % layers.length];
  const r = S.route;
  if (r) {
    // The pointer is still where the route ends, on something that is on both layers: no via is needed.
    const unmoved = Math.hypot(S.snap[0] - r.last[0], S.snap[1] - r.last[1]) < 1e-3;
    if (next === r.layer) r.pending = null;
    else if (!r.pending && unmoved && endReaches(r, next)) {
      r.layer = next;
      r.path = null;
    } else r.pending = { to: next };
    message(r.pending ? `Click to place the via to ${layerName(next)} · Space picks another layer` : `Routing ${r.signal} on ${layerName(next)}`);
  }
  S.opts.layer = next;
  // Copper on a hidden layer could not be seen being laid.
  if (!painter.visible(next)) await act('layer', { n: next, visible: true });
  renderOptions();
  draw();
  previewRoute();
}

// The points the route can connect to: the pads, vias and trace ends of the
// pieces of its signal that it has not started from.
const connectPoints = r => (r.air ? r.air.groups.filter((_, i) => i !== r.air.from).flat() : []);

// A via being carried is drawn to a connect point from further off than the
// pointer otherwise takes hold of a pad, as something to snap to.
function connectNear(r, at) {
  const [d, , p] = closestPair([at], connectPoints(r));
  if (!(d <= tolerance() * 3)) return null;
  return S.lands.find(l => l[2] > 0 && Math.hypot(l[0] - p[0], l[1] - p[1]) < 1e-3) || [p[0], p[1], 0, 0];
}

// Lays the route on to `point`, puts the via there and carries on from it on
// the new layer. On a connect point the route is finished there; a pad or via
// that already reaches both layers needs no new via.
async function placeVia(point) {
  const r = S.route, to = r.pending.to, from = r.layer;
  if (!await routeTo(point) || S.route !== r || !r.pending) return;
  const arrived = connectPoints(r).some(p => Math.hypot(p[0] - r.last[0], p[1] - r.last[1]) < 1e-3);
  if (!(endReaches(r, from) && endReaches(r, to))) r.vias.push(r.last);
  r.layer = to;
  r.pending = null;
  if (arrived) return finishRoute();
  message(`Routing ${r.signal} · Enter completes · Backspace steps back · Space changes layer · Esc stops and keeps what is laid`);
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

// The via still to be placed: under the pointer, ringed in the colour of the
// layer it leads to and saying which that is.
function paintPendingVia(ctx, p, r) {
  const px = 1 / p.view.k, tip = r.path ? r.path.pts[r.path.pts.length - 1] : S.snap;
  const size = Math.max(r.path?.via || r.viaSize || S.opts.drill * 2, 8 * px);
  paintVia(ctx, p, tip, size);
  ctx.strokeStyle = p.color(r.pending.to);
  ctx.lineWidth = 3 * px;
  ctx.beginPath();
  ctx.arc(tip[0], tip[1], size / 2 + 2.5 * px, 0, Math.PI * 2);
  ctx.stroke();
  ctx.save();
  // Lettering is set in screen pixels, the right way up.
  ctx.translate(tip[0] + size / 2 + 8 * px, tip[1] + size / 2 + 8 * px);
  ctx.scale(px, -px);
  ctx.font = '600 13px system-ui, sans-serif';
  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  const text = `Via to ${layerName(r.pending.to)}`, width = ctx.measureText(text).width;
  ctx.fillStyle = 'rgba(0,0,0,.75)';
  ctx.fillRect(-6, -11, width + 12, 22);
  ctx.fillStyle = '#ffffff';
  ctx.fillText(text, 0, 0);
  ctx.restore();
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
  if (r.errors && S.prefs.liveDrc) hatchPlaces(ctx, p, r.errors);
  if (r.pending) paintPendingVia(ctx, p, r);
  checkRoute();
}
