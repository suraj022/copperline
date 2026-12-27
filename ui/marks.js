// What the checks (ERC, DRC) found, marked on the drawing where it is, so that
// it can be put right there. The list is in the Checks panel; a small bar steps
// through the findings, and the check runs again by itself after a change.

const Marks = { at: -1, timer: 0 };
const MARK_COLOURS = { error: '#ff3b30', warning: '#ffb020' };

const findings = () => (S.screen === 'edit' && S.issues && S.issues.view === S.view ? S.issues.list : []);

// Those still to be dealt with, errors before warnings, as the list has them.
// A difference between schematic and board has no place to point at.
const openFindings = () => findings().map((i, k) => [i, k]).filter(([i]) => !i.approved);
const placed = i => i.kind !== 'Board mismatch' && (S.view !== 'sch' || i.sheet === S.sheet);

function onScreen(p, x, y) {
  const s = p.size();
  return [s.w / 2 + (x - p.view.x) * p.view.k, s.h / 2 - (y - p.view.y) * p.view.k];
}

// The finding whose mark is under a point of the drawing, if any.
function markAt([px, py]) {
  let found = null, best = 13;
  for (const [i, k] of openFindings()) {
    if (!placed(i)) continue;
    const [x, y] = onScreen(painter, i.x, i.y), d = Math.hypot(x - px, y - py);
    // The one being looked at wins where several share a place.
    if (d < best || (d < 13 && k === Marks.at)) { found = k; best = k === Marks.at ? -1 : d; }
  }
  return found;
}

function paintMarks(ctx, p) {
  const list = openFindings().filter(([i]) => placed(i));
  if (!list.length) return;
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
  for (const [i, k] of list) {
    const [x, y] = onScreen(p, i.x, i.y);
    if (k === Marks.at || x < -20 || y < -20 || x > s.w + 20 || y > s.h + 20) continue;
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

// The bar over the drawing: which finding is shown, and what it says.
function renderMarks() {
  const bar = $('#marks'), mine = S.screen === 'edit' && S.issues && S.issues.view === S.view;
  bar.classList.toggle('hidden', !mine);
  if (!mine) { $('#marktip').classList.add('hidden'); return; }
  const open = openFindings(), now = open.findIndex(([, k]) => k === Marks.at);
  const name = S.view === 'sch' ? 'ERC' : 'DRC', current = now >= 0 ? open[now][0] : null;
  bar.innerHTML = `<div class="marksrow"><b>${name}</b>`
    + (open.length
      ? `<button data-mark="-1" title="Previous (Shift+F8)">‹</button><span>${now >= 0 ? `${now + 1} of ${open.length}` : `${open.length} to look at`}</span><button data-mark="1" title="Next (F8)">›</button>`
      : '<span>✓ No problems</span>')
    + '<button data-mark="clear" title="Take the marks off">×</button></div>'
    + (current ? `<div class="markssay ${current.severity}"><b>${esc(current.kind)}</b> ${esc(current.message)}</div>` : '');
}

function stepMark(by) {
  const open = openFindings();
  if (!open.length) return;
  const now = open.findIndex(([, k]) => k === Marks.at);
  const next = now < 0 ? (by > 0 ? 0 : open.length - 1) : (now + by + open.length) % open.length;
  goIssue(open[next][1]);
}

function showMark(k) {
  Marks.at = k;
  renderMarks();
  if (S.tab === 'check') {
    renderPanel();
    $('#panel .issue.on')?.scrollIntoView({ block: 'nearest' });
  }
  draw();
}

function clearMarks() {
  clearTimeout(Marks.timer);
  S.issues = null;
  Marks.at = -1;
  renderMarks();
  renderPanel();
  draw();
}

// Called after every change to what is shown: the findings are looked for
// again once the person pauses.
function marksChanged() {
  renderMarks();
  clearTimeout(Marks.timer);
  if (S.screen === 'edit' && S.issues && S.issues.view === S.view) Marks.timer = setTimeout(recheck, 700);
}

async function recheck() {
  const issues = S.issues;
  if (!issues || issues.view !== S.view || S.screen !== 'edit') return;
  // Not in the middle of a drag, a wire or a route.
  if (S.down && !S.down.released || S.drag || S.carry || S.route || S.wire) { Marks.timer = setTimeout(recheck, 700); return; }
  let list;
  try { list = await call(issues.view === 'sch' ? 'erc' : 'drc'); } catch { return; }
  if (S.issues !== issues) return;
  const looking = issues.list[Marks.at]?.hash;
  const same = JSON.stringify(list) === JSON.stringify(issues.list);
  issues.list = list;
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

// Pointing at a mark says what it is; pressing on one picks it in the list.
// Neither gets in the way of editing what lies under it.
canvas.addEventListener('pointermove', () => {
  const tip = $('#marktip'), k = S.drag || S.pan || S.box ? null : markAt(S.px);
  tip.classList.toggle('hidden', k === null);
  if (k === null) return;
  const i = S.issues.list[k];
  tip.innerHTML = `<b>${esc(i.kind)}</b>${esc(i.message)}`;
  const stage = $('#stage').getBoundingClientRect();
  tip.style.left = `${Math.max(8, Math.min(S.px[0] + 16, stage.width - tip.offsetWidth - 8))}px`;
  tip.style.top = `${Math.max(8, Math.min(S.px[1] + 18, stage.height - tip.offsetHeight - 8))}px`;
});
canvas.addEventListener('pointerleave', () => $('#marktip').classList.add('hidden'));
canvas.addEventListener('pointerdown', e => {
  if (e.button !== 0) return;
  const k = markAt(S.px);
  if (k !== null) showMark(k);
});

document.addEventListener('keydown', e => {
  if (e.key !== 'F8' || !findings().length) return;
  e.preventDefault();
  stepMark(e.shiftKey ? -1 : 1);
});
