// The forward and back annotation check: a window listing what differs between
// the schematic and its board, with the ways of putting each thing right.
// Uses the helpers in app.js.
'use strict';

async function fbDialog() {
  const r = await call('fb_check').catch(e => { toast(String(e), true); return null; });
  if (!r) return;
  if (!r.ready) return toast('Open a schematic together with its board to compare them.', true);
  const rows = r.differences.map((d, i) => `<div class="fbrow"><div class="fbtext">${esc(d.message)}</div>
    <div class="fbways">${d.sch || d.brd ? `<button class="btn" data-fbshow="${i}">Show</button>` : ''}${d.ways.map((w, j) => `<button class="btn" data-fb="${i}" data-way="${j}">${esc(w.label)}</button>`).join('')}</div></div>`).join('');
  const more = r.count - r.differences.length;
  modal(`<h2>Schematic and board check</h2>` + (r.count
    ? `<div class="muted">${r.count} difference${r.count === 1 ? '' : 's'}. Fix them one at a time, or take one side’s word for all of them. Every fix can be undone.</div>
      <div class="fblist">${rows}${more > 0 ? `<div class="muted">…and ${more} more.</div>` : ''}</div>`
    : '<div class="fbgood">The schematic and the board match.</div>')
    + `<div class="buttons">${r.count ? '<button class="btn" data-fball="sch">Fix all: board follows schematic</button><button class="btn" data-fball="brd">Fix all: schematic follows board</button>' : ''}<button class="btn primary" data-act="close">Close</button></div>`, true);
  $('#modalcard').onclick = async e => {
    const one = e.target.closest('[data-fb]'), all = e.target.closest('[data-fball]'), show = e.target.closest('[data-fbshow]');
    if (show) return fbShow(r.differences[+show.dataset.fbshow]);
    if (!one && !all) return;
    if (one) {
      const d = r.differences[+one.dataset.fb];
      if (await act('fb_fix', { key: d.key, way: d.ways[+one.dataset.way].way }) === null) return;
    } else {
      const left = await act('fb_fix_all', { way: all.dataset.fball });
      if (left === null) return;
      // `act` gives true where the answer is nothing, and 0 comes through as 0.
      if (left > 0) toast(`${left} difference${left === 1 ? '' : 's'} can only be settled the other way, or by hand.`, true);
    }
    S.issues = null;
    renderPanel();
    fbDialog();
  };
}

// Goes to where a difference is, on the side being looked at if it is there.
async function fbShow(d) {
  const view = (S.view === 'sch' && d.sch) || !d.brd ? 'sch' : 'brd';
  const at = d[view];
  closeModal();
  await switchView(view);
  if (view === 'sch' && at.sheet !== S.sheet) { S.sheet = at.sheet; await refresh(); }
  painter.view.x = at.x;
  painter.view.y = at.y;
  painter.view.k = Math.max(painter.view.k, view === 'sch' ? 14 : 30);
  await select(await call('pick', { x: at.x, y: at.y, tol: 0.3 }).then(ids => ids.slice(0, 1)));
  toast(d.message);
}

// Says so when a pair that does not match is opened.
async function fbWarn() {
  const r = await call('fb_check').catch(() => null);
  if (r?.ready && r.count) fbDialog();
}
