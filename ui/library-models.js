// Searching library.io's 3D models and putting one on a part. Looking needs no
// sign-in; downloading uses the person's own Autodesk sign-in.

const FIND = { part: '', words: '', results: [], total: 0, asked: 0, busy: false, note: '' };

function libraryDialog() {
  const part = v3Picked();
  if (!part) return;
  FIND.part = part.name;
  modal(`<h2>3D models on library.io</h2>
    <p class="muted">For <b>${esc(part.name)}</b> · ${esc(part.footprint)}. What you type here is sent to library.io. Downloading a model uses your Autodesk sign-in.</p>
    <form id="findform" class="findbar"><input id="findwords" placeholder="Try: USB type C, SOT-23, tactile switch" value="${esc(FIND.words)}" autocomplete="off"><button class="btn primary">Search</button></form>
    <div id="findnote" class="muted"></div>
    <div class="dlbox"></div>
    <div id="findlist" class="scroll findgrid"></div>
    <div class="buttons"><button class="btn" data-find="more">Show more</button><button class="btn" data-act="close">Close</button></div>`, true);
  $('#findform').onsubmit = e => {
    e.preventDefault();
    FIND.words = $('#findwords').value.trim();
    if (FIND.words) librarySearch(false);
  };
  $('#modalcard').onclick = e => {
    const d = e.target.closest('[data-find]')?.dataset;
    if (!d) return;
    if (d.find === 'more') librarySearch(true);
    // The name is kept without any markup its maker put in it.
    else libraryUse(FIND.part, d.find, (FIND.results.find(m => m.id === d.find)?.name ?? '').replace(/<[^>]*>/g, ''));
  };
  libraryShow();
  progressShow();
  $('#findwords').focus();
}

async function librarySearch(more) {
  const asked = ++FIND.asked;
  if (!more) { FIND.results = []; FIND.total = 0; }
  FIND.note = 'Searching…';
  libraryShow();
  try {
    // A page may hold nothing that can be used, so look a few pages on.
    const before = usable().length;
    for (let page = 0; page < 4; page++) {
      const found = await invoke('library_search', { words: FIND.words, start: FIND.results.length });
      // Only the answer to the latest question counts.
      if (asked !== FIND.asked) return;
      FIND.results.push(...found.results);
      FIND.total = found.results.length ? found.total : FIND.results.length;
      if (usable().length > before || FIND.results.length >= FIND.total) break;
    }
    const left = FIND.results.length - usable().length;
    FIND.note = !FIND.results.length ? 'Nothing found. Try fewer or different words.'
      : `${usable().length} with a STEP file` + (left ? `; ${left} without one left out` : '')
        + (FIND.results.length < FIND.total ? ` (${FIND.results.length} of ${FIND.total} looked through)` : '');
  } catch (e) {
    if (asked !== FIND.asked) return;
    FIND.note = String(e);
  }
  libraryShow();
}

// Only a model with a STEP file can go on the board.
const usable = () => FIND.results.filter(m => m.step);

// Names and descriptions come from other people; only their words are shown.
const plainWords = text => esc(String(text).replace(/<[^>]*>/g, ' '));

function libraryShow() {
  const list = $('#findlist');
  if (!list) return;
  $('#findnote').textContent = FIND.note;
  const at = list.scrollTop;
  list.innerHTML = usable().map(m => `<div class="found"><img src="${esc(m.picture)}" alt="" loading="lazy">
    <b>${plainWords(m.name)}</b><small>${plainWords(m.maker)}</small><span class="muted">${plainWords(m.description)}</span>
    <button class="btn" data-find="${esc(m.id)}" ${FIND.busy ? 'disabled' : ''}>Use this model</button></div>`).join('');
  list.scrollTop = at;
  // A model without a picture keeps its space.
  for (const img of list.querySelectorAll('img')) img.onerror = () => { img.style.visibility = 'hidden'; };
  $('#modalcard [data-find=more]').hidden = FIND.results.length >= FIND.total;
}

async function libraryUse(part, id, name) {
  if (FIND.busy) return;
  FIND.busy = true;
  FIND.note = '';
  libraryShow();
  modelProgress(1, 1, name);
  try {
    const added = await invoke('library_use', { part, id, name });
    progressEnd();
    if (added) {
      if ($('#findlist')) closeModal();
      FIND.note = '';
      toast(`${name} is now on ${part}’s footprint. If it sits wrong, use Move, Turn or “Centre on footprint”.`);
      await v3Reload();
    } else {
      // Not signed in: carry on with this model once that is done.
      MODELS.after = () => libraryUse(part, id, name);
      FIND.note = 'Sign in using the Autodesk window that just opened.';
      await invoke('autodesk_signin');
    }
  } catch (e) {
    progressEnd();
    FIND.note = String(e);
    toast(String(e), true);
  }
  FIND.busy = false;
  libraryShow();
}
