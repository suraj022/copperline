// What the checks (ERC, DRC) found, marked on the drawing where it is, so that
// it can be approved or put right there: clicking an error opens a card beside
// it with what is wrong and what can be done. As in the original, the board is
// checked again after every change and while routing (Live DRC), and each error
// is hatched where it is. The list is in the Checks panel; a small bar steps
// through the findings.

// at: the finding whose card is open; here: all those under the last click, by
// name; anchor: where on the drawing that click was.
const Marks = { at: -1, here: [], anchor: null, press: null, timer: 0, running: false, again: false };
const MARK_COLOURS = { error: '#ff3b30', warning: '#ffb020' };
const FIX_NAMES = { width: 'Fix: widen the trace', drill: 'Fix: enlarge the drill', route: 'Route it', ripup: 'Rip up this trace' };
// What each finding means for the person, and how it is put right.
const ADVICE = {
  Clearance: 'Copper of two signals is closer than the design rules allow. Drag the trace or move the part until the gap is wide enough, or rip the trace up and lay it again. Approve it if your board maker can manage this gap.',
  Overlap: 'Copper that should be apart is touching, which would short the two. Move or reroute one of them.',
  Width: 'This trace is thinner than the board maker is asked to make. Fix widens it to the smallest width allowed.',
  'Drill Size': 'This hole is smaller than the rules allow. A via can be enlarged here; a pad or hole gets its drill from its part in the library.',
  'Drill Distance': 'Too little board is left between two holes. Move one of them further away.',
  Dimension: 'Copper this near the edge may be cut when the board is made. Move it inwards, or make the outline larger.',
  Restrict: 'This lies inside an area where it is not allowed. Move it out.',
  Airwire: 'These two points belong to the same signal and still need a trace between them.',
  Supply: 'A supply symbol has to sit on a net.',
  Unconnected: 'Nothing is connected to this pin. Draw a net to it, or approve it if it is meant to be left open.',
  'Close wires': 'These wires look joined but are not. Drag one end onto the other.',
  Outputs: 'Two things would drive this net against each other.',
  Power: 'Check that this power pin is on the supply you mean.',
  'Hidden link': 'Add a label so that it can be seen that this net goes on elsewhere.',
  'One pin': 'A net with a single pin connects nothing.',
  Value: 'This part is expected to have a value.',
};

const liveDrc = () => !!S.prefs?.liveDrc && S.screen === 'edit' && S.view === 'brd' && !!S.state.brd;
const findings = () => (S.screen === 'edit' && S.issues && S.issues.view === S.view ? S.issues.list : []);

// Those still to be dealt with. A difference between schematic and board has no
// place to point at.
const openFindings = () => findings().map((i, k) => [i, k]).filter(([i]) => !i.approved);
const placed = i => i.kind !== 'Board mismatch' && (S.view !== 'sch' || i.sheet === S.sheet);
const many = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;

function onScreen(p, x, y) {
  const s = p.size();
  return [s.w / 2 + (x - p.view.x) * p.view.k, s.h / 2 - (y - p.view.y) * p.view.k];
}

// The distance in pixels from a point to a line on screen.
function lineDistance([px, py], pts) {
  if (pts.length === 1) return Math.hypot(pts[0][0] - px, pts[0][1] - py);
  let best = Infinity;
  for (let n = 1; n < pts.length; n++) {
    const [ax, ay] = pts[n - 1], dx = pts[n][0] - ax, dy = pts[n][1] - ay;
    const t = Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy || 1)));
    best = Math.min(best, Math.hypot(ax + dx * t - px, ay + dy * t - py));
  }
  return best;
}

// The findings under a point of the drawing, the nearest first: anywhere on the
// striped area, the ring, or the airwire. Errors come before airwires.
function marksUnder(px) {
  const found = [];
  for (const [i, k] of openFindings()) {
    if (!placed(i)) continue;
    const striped = i.kind !== 'Airwire' && i.line?.length && i.r > 0;
    const pts = (striped ? i.line : i.to ? [[i.x, i.y], i.to] : [[i.x, i.y]]).map(q => onScreen(painter, q[0], q[1]));
    const d = lineDistance(px, pts), limit = striped ? Math.max(i.r * painter.view.k, 8) + 3 : i.to ? 6 : 13;
    const spot = lineDistance(px, [onScreen(painter, i.x, i.y)]);
    if (d <= limit || spot <= 13) found.push({ k, far: Math.min(d, spot) + (i.kind === 'Airwire' ? 1000 : 0) });
  }
  return found.sort((a, b) => a.far - b.far).map(f => f.k);
}

// Slanted stripes, as the original hatches its error areas.
const hatches = {};
function hatchOf(ctx, colour) {
  if (!hatches[colour]) {
    const tile = document.createElement('canvas');
    tile.width = tile.height = 8;
    const g = tile.getContext('2d');
    g.fillStyle = colour + '40';
    g.fillRect(0, 0, 8, 8);
    g.strokeStyle = colour;
    g.lineWidth = 2.6;
    g.beginPath();
    for (const [x0, y0, x1, y1] of [[-2, 10, 10, -2], [-2, 2, 2, -2], [6, 10, 10, 6]]) { g.moveTo(x0, y0); g.lineTo(x1, y1); }
    g.stroke();
    hatches[colour] = tile;
  }
  return ctx.createPattern(hatches[colour], 'repeat');
}

// Hatches the places of some findings, at least large enough to be seen.
function hatchPlaces(ctx, p, list) {
  ctx.save();
  const dpr = window.devicePixelRatio || 1;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.globalAlpha = 1;
  ctx.lineCap = ctx.lineJoin = 'round';
  for (const i of list) {
    if (!i.line?.length || !(i.r > 0)) continue;
    const pts = i.line.map(q => onScreen(p, q[0], q[1]));
    ctx.strokeStyle = hatchOf(ctx, MARK_COLOURS[i.severity] || MARK_COLOURS.error);
    ctx.lineWidth = Math.max(2 * i.r * p.view.k, 16);
    ctx.beginPath();
    ctx.moveTo(...pts[0]);
    if (pts.length === 1) ctx.lineTo(pts[0][0] + 0.01, pts[0][1]);
    else for (const q of pts.slice(1)) ctx.lineTo(...q);
    ctx.stroke();
  }
  ctx.restore();
}

function paintMarks(ctx, p) {
  placePop(p);
  const list = openFindings().filter(([i]) => placed(i));
  if (!list.length) return;
  // Airwires are seen already; they are ringed only when being looked at.
  hatchPlaces(ctx, p, list.filter(([i]) => i.kind !== 'Airwire').map(([i]) => i));
  const dpr = window.devicePixelRatio || 1, s = p.size();
  ctx.save();
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.globalAlpha = 1;
  const ring = (x, y, r, colour, width) => {
    ctx.beginPath();
    ctx.arc(x, y, r, 0, Math.PI * 2);
    // Edged in white, to stand out on copper of any colour.
    ctx.strokeStyle = '#ffffff';
    ctx.lineWidth = width + 2;
    ctx.stroke();
    ctx.strokeStyle = colour;
    ctx.lineWidth = width;
    ctx.stroke();
  };
  // Findings of the schematic have no area to hatch.
  for (const [i, k] of list) {
    if (i.line?.length || i.kind === 'Airwire' || k === Marks.at) continue;
    const [x, y] = onScreen(p, i.x, i.y);
    if (x < -20 || y < -20 || x > s.w + 20 || y > s.h + 20) continue;
    ring(x, y, 8, MARK_COLOURS[i.severity] || MARK_COLOURS.error, 2);
  }
  const current = list.find(([, k]) => k === Marks.at)?.[0];
  if (current) {
    const [x, y] = onScreen(p, current.x, current.y), colour = MARK_COLOURS[current.severity] || MARK_COLOURS.error;
    if (current.to) {
      const [tx, ty] = onScreen(p, ...current.to);
      ctx.setLineDash([6, 4]);
      ctx.strokeStyle = colour;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(tx, ty);
      ctx.stroke();
      ctx.setLineDash([]);
      ring(tx, ty, 8, colour, 2);
    }
    ring(x, y, 18, colour, 3);
    ctx.strokeStyle = colour;
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
      ctx.moveTo(x + dx * 18, y + dy * 18);
      ctx.lineTo(x + dx * 28, y + dy * 28);
    }
    ctx.stroke();
  }
  ctx.restore();
}

const beforeMarks = overlay.paint;
overlay.paint = function (ctx, p) {
  beforeMarks.call(this, ctx, p);
  paintMarks(ctx, p);
};

// The bar over the drawing: which finding is shown, what it says, and what can
// be done about it.
function renderMarks() {
  const bar = $('#marks'), mine = S.screen === 'edit' && S.issues && S.issues.view === S.view;
  bar.classList.toggle('hidden', !mine);
  renderPop();
  if (!mine) { $('#marktip').classList.add('hidden'); return; }
  const open = openFindings(), now = open.findIndex(([, k]) => k === Marks.at);
  const name = S.view === 'sch' ? 'ERC' : 'DRC';
  const air = open.filter(([i]) => i.kind === 'Airwire').length;
  const count = S.view === 'sch' ? `${open.length} to look at`
    : [open.length - air && many(open.length - air, 'error'), air && many(air, 'airwire')].filter(Boolean).join(' · ');
  const state = !S.issues.ready ? '<span>Checking…</span>'
    : !open.length ? '<span>✓ No problems</span>'
      : `<button data-mark="-1" title="Previous (Shift+F8)">‹</button><span>${now >= 0 ? `${now + 1} of ${open.length}` : count}</span><button data-mark="1" title="Next (F8)">›</button>`;
  bar.innerHTML = `<div class="marksrow"><b>${name}</b>${state}`
    + `<button data-mark="clear" title="${liveDrc() ? 'Turn live checking off' : 'Take the marks off'}">×</button></div>`;
}

const shownFinding = () => (S.screen === 'edit' && S.issues?.view === S.view ? S.issues.list[Marks.at] : null);

// The card beside an error: what it is, and what can be done.
function renderPop() {
  const pop = $('#markpop'), i = shownFinding();
  pop.classList.toggle('hidden', !i);
  if (!i) return;
  const here = Marks.here.filter(h => S.issues.list.some(f => f.hash === h && !f.approved));
  const at = here.indexOf(i.hash);
  // Two pads of one part can only be changed where the part is drawn.
  const footprint = i.kind === 'Clearance' && i.obj?.length === 2 && i.obj[0] === i.obj[1];
  const advice = footprint ? 'Both are pads of one part, so the gap is set by its footprint in the library. Approve it if your board maker can manage it.' : ADVICE[i.kind];
  pop.innerHTML = `<div class="pophead"><b class="${i.severity}">${esc(i.kind)}</b>`
    + (at >= 0 && here.length > 1 ? `<span class="popmore"><button data-pop="-1" title="Previous one here">‹</button>${at + 1} of ${here.length} here<button data-pop="1" title="Next one here">›</button></span>` : '')
    + `<button data-pop="close" title="Close (Esc)">×</button></div>`
    + `<div class="popsay">${esc(i.message)}</div>`
    + (i.detail ? `<div class="popdetail">${esc(i.detail)}</div>` : '')
    + (advice ? `<div class="muted">${advice}</div>` : '')
    + `<div class="marksdo"><button class="btn" data-do="approve">${i.approved ? 'Disapprove' : 'Approve'}</button>`
    + (i.fix && !i.approved ? `<button class="btn primary" data-do="fix">${FIX_NAMES[i.fix]}</button>` : '')
    + '</div>';
  placePop(painter);
}

// Beside the place it speaks of, on whichever side there is room.
function placePop(p) {
  const pop = $('#markpop'), i = shownFinding();
  if (!i) { pop.classList.add('hidden'); return; }
  const s = p.size(), [x, y] = onScreen(p, ...(Marks.anchor || [i.x, i.y]));
  const away = !placed(i) && i.kind !== 'Board mismatch' || x < 0 || y < 0 || x > s.w || y > s.h;
  pop.classList.toggle('hidden', away);
  if (away) return;
  const w = pop.offsetWidth, h = pop.offsetHeight, gap = 34;
  const left = x + gap + w < s.w - 8 ? x + gap : x - gap - w;
  pop.style.left = `${Math.max(8, left)}px`;
  pop.style.top = `${Math.max(8, Math.min(y - h / 2, s.h - h - 8))}px`;
}

function closePop() {
  if (Marks.at < 0) return;
  Marks.at = -1;
  renderMarks();
  if (S.tab === 'check') renderPanel();
  draw();
}

function stepMark(by) {
  const open = openFindings();
  if (!open.length) return;
  const now = open.findIndex(([, k]) => k === Marks.at);
  const next = now < 0 ? (by > 0 ? 0 : open.length - 1) : (now + by + open.length) % open.length;
  goIssue(open[next][1]);
}

function showMark(k, here = [k], anchor = null) {
  Marks.at = k;
  Marks.here = here.map(n => S.issues.list[n]?.hash);
  Marks.anchor = anchor;
  renderMarks();
  if (S.tab === 'check') {
    renderPanel();
    $('#panel .issue.on')?.scrollIntoView({ block: 'nearest' });
  }
  draw();
}

async function approveFindings(list, on) {
  if (!list.length) return;
  if (await act('approve', { hashes: list.map(i => i.hash), on }) === null) return;
  for (const i of list) i.approved = on;
  // On to the next one under the same click, if the one on the card is done with.
  const shown = S.issues?.list[Marks.at];
  if (on && list.includes(shown)) Marks.at = S.issues.list.findIndex(f => !f.approved && Marks.here.includes(f.hash));
  renderPanel();
  renderMarks();
  draw();
}

async function fixFinding(k) {
  const i = S.issues.list[k];
  if (!i?.fix) return;
  if (i.fix === 'ripup') {
    if (await act('ripup', { ids: [i.obj[0]] }) !== null) toast('Trace taken up: route it again. Undo takes it back.');
    return;
  }
  if (i.fix !== 'route') {
    if (await act('drc_fix', { fix: i.fix, id: i.obj[0] }) !== null) toast('Fixed. Undo takes it back.');
    return;
  }
  await goIssue(k);
  Marks.at = -1;
  renderMarks();
  setTool('route');
  const hit = await call('signal_at', { x: i.x, y: i.y, tol: 0.3, layer: S.opts.layer });
  if (hit) startRoute(hit);
}

function clearMarks() {
  clearTimeout(Marks.timer);
  if (liveDrc()) {
    setPrefs({ prefs: { liveDrc: false } });
    toast('Live DRC is off. Turn it on again on the Checks tab.');
  }
  S.issues = null;
  Marks.at = -1;
  renderMarks();
  renderPanel();
  draw();
}

// Called after every change to what is shown: the findings are looked for
// again once the person pauses.
function marksChanged() {
  if (liveDrc() && S.issues?.view !== 'brd') {
    // What ERC found is put by for the way back to the schematic.
    if (S.issues) Marks.kept = { ...S.issues, name: S.state.name };
    S.issues = { view: 'brd', list: [], ready: false };
    Marks.at = -1;
  } else if (S.view === 'sch' && Marks.kept?.name === S.state.name && S.issues?.view !== 'sch') {
    S.issues = Marks.kept;
    Marks.kept = null;
    Marks.at = -1;
  }
  renderMarks();
  clearTimeout(Marks.timer);
  if (S.screen === 'edit' && S.issues && S.issues.view === S.view) Marks.timer = setTimeout(recheck, S.issues.ready ? 300 : 50);
}

async function recheck() {
  const issues = S.issues;
  if (!issues || issues.view !== S.view || S.screen !== 'edit') return;
  // Not in the middle of a drag, a wire or a route, and one check at a time.
  if (Marks.running) { Marks.again = true; return; }
  if (S.down && !S.down.released || S.drag || S.carry || S.route || S.wire) { Marks.timer = setTimeout(recheck, 500); return; }
  Marks.running = true;
  let list = null;
  try { list = await call(issues.view === 'sch' ? 'erc' : 'drc'); } catch { /* the design was closed */ }
  Marks.running = false;
  if (Marks.again) {
    Marks.again = false;
    Marks.timer = setTimeout(recheck, 50);
  }
  if (!list || S.issues !== issues) return;
  const looking = issues.list[Marks.at]?.hash;
  const same = issues.ready && JSON.stringify(list) === JSON.stringify(issues.list);
  issues.list = list;
  issues.ready = true;
  Marks.at = list.findIndex(i => i.hash === looking);
  if (same) return;
  renderMarks();
  if (S.tab === 'check') renderPanel();
  draw();
}

$('#marks').addEventListener('click', e => {
  const way = e.target.closest('[data-mark]')?.dataset.mark;
  if (way === 'clear') clearMarks();
  else if (way) stepMark(+way);
});

$('#markpop').addEventListener('click', e => {
  const move = e.target.closest('[data-pop]')?.dataset.pop;
  const what = e.target.closest('[data-do]')?.dataset.do;
  const i = shownFinding();
  if (move === 'close') closePop();
  else if (move) {
    const here = Marks.here.map(h => S.issues.list.findIndex(f => f.hash === h && !f.approved)).filter(n => n >= 0);
    Marks.at = here[(here.indexOf(Marks.at) + +move + here.length) % here.length];
    renderMarks();
    if (S.tab === 'check') renderPanel();
    draw();
  } else if (what === 'approve' && i) approveFindings([i], !i.approved);
  else if (what === 'fix') fixFinding(Marks.at);
});

// Pointing at a mark says what it is; clicking it opens its card. A press that
// turns into a drag still moves what lies under it.
canvas.addEventListener('pointermove', () => {
  const tip = $('#marktip'), k = S.drag || S.pan || S.box || S.route ? null : marksUnder(S.px)[0] ?? null;
  const quiet = k === null || k === Marks.at;
  tip.classList.toggle('hidden', quiet);
  if (quiet) return;
  const i = S.issues.list[k];
  tip.innerHTML = `<b>${esc(i.kind)}</b>${esc(i.message)}`;
  const stage = $('#stage').getBoundingClientRect();
  tip.style.left = `${Math.max(8, Math.min(S.px[0] + 16, stage.width - tip.offsetWidth - 8))}px`;
  tip.style.top = `${Math.max(8, Math.min(S.px[1] + 18, stage.height - tip.offsetHeight - 8))}px`;
});
canvas.addEventListener('pointerleave', () => $('#marktip').classList.add('hidden'));
canvas.addEventListener('pointerdown', e => {
  Marks.press = e.button === 0 && S.tool === 'select' && !S.ghost && !S.carry && !S.space ? S.px.slice() : null;
  if (!Marks.press && e.button === 0 && !S.space) closePop();
});
canvas.addEventListener('pointerup', () => {
  const press = Marks.press;
  Marks.press = null;
  if (!press || Math.hypot(S.px[0] - press[0], S.px[1] - press[1]) > 4) return;
  const under = marksUnder(S.px);
  if (!under.length) return closePop();
  $('#marktip').classList.add('hidden');
  showMark(under.includes(Marks.at) ? Marks.at : under[0], under, S.mouse.slice());
});

document.addEventListener('keydown', e => {
  if (e.key === 'Escape') return closePop();
  if (e.key !== 'F8' || !findings().length) return;
  e.preventDefault();
  stepMark(e.shiftKey ? -1 : 1);
});
