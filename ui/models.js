// Real 3D models from library.io, using the person's own Autodesk sign-in. The
// password is typed on Autodesk's page, in a window of its own. Downloaded
// models are kept on this computer and go into the STEP export.

// `after` is what was waiting for a sign-in, if not the board's own models.
const MODELS = { busy: false, report: '', after: null };

async function modelsDialog() {
  if (!S.state.brd) { toast('There is no board yet.', true); return; }
  let have, signedIn;
  try {
    have = await call('models_status');
    signedIn = await invoke('autodesk_signed_in');
  } catch (e) { toast(String(e), true); return; }
  const missing = have.packages - have.have;
  const found = have.packages
    ? `<p>${have.parts} parts on this board name an Autodesk 3D model (${have.packages} different). <b>${have.have} of ${have.packages}</b> ${have.have === 1 ? 'is' : 'are'} on this computer.</p>`
    : '<p>No part on this board names an Autodesk 3D model. Only parts from Autodesk’s managed libraries do.</p>';
  modal(`<h2>Autodesk 3D models</h2>${found}
    <p class="muted">You type your password on Autodesk’s own sign-in page; Copperline never sees it, and forgets the sign-in when you close the app. Downloaded models stay on this computer and are used in the 3D view and in <b>Export STEP</b>.</p>
    <div id="modelstatus" class="muted">${MODELS.report}</div>
    <div class="dlbox"></div>
    <div class="buttons"><button class="btn" data-act="close">Close</button>${
      signedIn ? '<button class="btn" data-models="out">Sign out</button>' : ''}${
      missing ? `<button class="btn primary" data-models="${signedIn ? 'get' : 'in'}" ${MODELS.busy ? 'disabled' : ''}>${signedIn ? `Download ${missing}` : 'Sign in and download'}</button>` : ''}</div>`);
  progressShow();
  $('#modalcard').onclick = async e => {
    const what = e.target.closest('[data-models]')?.dataset.models;
    if (what === 'in') {
      MODELS.after = null;
      MODELS.report = 'Sign in using the Autodesk window that just opened.';
      $('#modelstatus').textContent = MODELS.report;
      try { await invoke('autodesk_signin'); } catch (err) { toast(String(err), true); }
    } else if (what === 'get') modelsDownload();
    else if (what === 'out') {
      await invoke('autodesk_signout');
      MODELS.report = '';
      toast('Signed out.');
      modelsDialog();
    }
  };
}

const modelsOpen = () => !!$('#modelstatus');

function autodeskSignedIn() {
  toast('Signed in to Autodesk.');
  const after = MODELS.after;
  MODELS.after = null;
  if (after) after();
  else modelsDownload();
}

// What is being downloaded, shown in the open dialog, else in a corner.
const DL = { on: false, at: 1, of: 1, name: '', got: 0, total: 0 };

function modelProgress(at, of, name) {
  Object.assign(DL, { on: true, at, of, name, got: 0, total: 0 });
  progressShow();
}

function modelBytes(got, total) {
  if (!DL.on) return;
  DL.got = got;
  DL.total = total;
  progressShow();
}

function progressEnd() {
  DL.on = false;
  progressShow();
}

function progressShow() {
  const open = $('#modal').classList.contains('hidden') ? null : $('#modalcard .dlbox');
  const corner = $('#dlfloat');
  corner.classList.toggle('hidden', !DL.on || !!open);
  for (const box of [open, corner]) if (box) progressFill(box);
}

// The words and the bar. The bar is kept and only resized, so that its moving
// stripe runs on while the size of a download is not known.
function progressFill(box) {
  if (!DL.on) { box.innerHTML = ''; return; }
  if (!box.firstElementChild) box.innerHTML = '<div class="dltext"></div><div class="dlbar" role="progressbar"><i></i></div>';
  const known = DL.total > 0 && DL.got <= DL.total;
  const size = bytes => (bytes < 1e6 ? `${Math.ceil(bytes / 1e3)} KB` : `${(bytes / 1e6).toFixed(1)} MB`);
  const what = DL.name ? (DL.of > 1 ? `${DL.at} of ${DL.of}: ${DL.name}` : DL.name) : 'models';
  box.querySelector('.dltext').textContent = `${DL.got ? 'Downloading' : 'Preparing'} ${what}`
    + (DL.got ? ` · ${size(DL.got)}${known ? ` of ${size(DL.total)}` : ''}` : '…');
  // Several models fill one bar between them.
  const part = known ? DL.got / DL.total : 0;
  const done = DL.of > 1 ? (DL.at - 1 + part) / DL.of : known ? part : null;
  const bar = box.querySelector('.dlbar');
  bar.classList.toggle('unknown', done === null);
  bar.firstChild.style.width = done === null ? '' : `${(done * 100).toFixed(1)}%`;
  if (done === null) bar.removeAttribute('aria-valuenow');
  else bar.setAttribute('aria-valuenow', Math.round(done * 100));
}

async function modelsDownload() {
  if (MODELS.busy) return;
  MODELS.busy = true;
  MODELS.report = '';
  if (modelsOpen()) await modelsDialog();
  modelProgress(1, 1, '');
  try {
    const done = await invoke('autodesk_fetch');
    const lines = [`Downloaded ${done.got} model${done.got === 1 ? '' : 's'}.`];
    if (done.none.length) lines.push(`${done.none.length} have no model on library.io and stay as blocks.`);
    if (done.failed.length) lines.push(`Could not get ${done.failed.length}: ${done.failed.slice(0, 3).join('; ')}`);
    MODELS.report = lines.map(esc).join('<br>');
    toast(lines[0], !done.got && done.failed.length > 0);
  } catch (e) {
    MODELS.report = esc(String(e));
    toast(String(e), true);
  }
  MODELS.busy = false;
  progressEnd();
  if (modelsOpen()) modelsDialog();
  // Show what has just arrived.
  v3Reload();
}
