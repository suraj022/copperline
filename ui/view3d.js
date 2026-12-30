// The board in three dimensions, seen without perspective. The two faces are
// pictures taken from the manufacturing preview, the walls (edge, holes and
// slots) come with the parts; a part stands as its 3D model where it has one,
// else as a plain block over its footprint.

const V3 = {
  data: null, model: null, yaw: -0.5, tilt: 0.95, k: 4, pan: [0, 0], centre: [0, 0], background: '', substrate: '',
  showParts: true, drag: null, frame: 0,
  // The drawing surface's graphics, built once.
  gl: null, scene: null,
  // Triangles of each model read so far, and those still being read.
  meshes: new Map(), reading: new Set(), failed: new Set(), worker: null,
  // The model editor and the part it is working on.
  editing: false, picked: null,
};

const V3_COLOURS = {
  chip: '#2b2d31', resistor: '#1d1d1f', capacitor: '#b08d57', electrolytic: '#33507a', led: '#c23b3b',
  connector: '#3a3d44', inductor: '#4a4a4a', metal: '#b9bec6', other: '#61656d',
};

const V3_VIEWS = { top: [0, 0], angle: [-0.5, 0.95], bottom: [Math.PI, Math.PI] };

const V3_SHADERS = [`
  attribute vec3 position, normal, colour;
  attribute vec2 uv;
  uniform mat4 place, camera;
  uniform mat3 turn;
  uniform float lit, mark;
  varying vec3 tint;
  varying vec2 at;
  void main() {
    gl_Position = camera * (place * vec4(position, 1.0));
    vec3 n = turn * (mat3(place[0].xyz, place[1].xyz, place[2].xyz) * normal);
    if (n.z < 0.0) n = -n;
    float light = 0.5 + 0.6 * max(0.0, dot(normalize(n + vec3(0.0, 0.0, 1e-6)), vec3(-0.35, 0.45, 0.82)));
    tint = mix(colour, vec3(1.0, 0.55, 0.1), mark * 0.65) * mix(1.0, light, lit);
    at = uv;
  }`, `
  precision mediump float;
  uniform sampler2D picture;
  uniform float textured;
  varying vec3 tint;
  varying vec2 at;
  void main() {
    if (textured > 0.5) {
      vec4 c = texture2D(picture, at);
      if (c.a < 0.5) discard;
      gl_FragColor = vec4(c.rgb / c.a, 1.0);
    } else gl_FragColor = vec4(tint, 1.0);
  }`];

const v3Identity = () => new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
const v3Rgb = hex => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255);

function v3Graphics() {
  if (V3.gl) return V3.gl;
  const canvas = $('#v3canvas'), options = { antialias: true, preserveDrawingBuffer: true };
  const gl = canvas.getContext('webgl2', options) || canvas.getContext('webgl', options);
  if (!gl) return null;
  const program = gl.createProgram();
  V3_SHADERS.forEach((source, i) => {
    const shader = gl.createShader(i ? gl.FRAGMENT_SHADER : gl.VERTEX_SHADER);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) console.error(gl.getShaderInfoLog(shader));
    gl.attachShader(program, shader);
  });
  ['position', 'normal', 'colour', 'uv'].forEach((name, i) => gl.bindAttribLocation(program, i, name));
  gl.linkProgram(program);
  gl.useProgram(program);
  const uniform = Object.fromEntries(['place', 'camera', 'turn', 'lit', 'mark', 'textured'].map(n => [n, gl.getUniformLocation(program, n)]));
  return V3.gl = { gl, uniform, mipmaps: typeof WebGL2RenderingContext !== 'undefined' && gl instanceof WebGL2RenderingContext };
}

// A set of triangles on the graphics card; each list is three numbers a corner,
// the texture places two.
function v3Upload(positions, normals, colours, uvs) {
  const { gl } = V3.gl;
  const buffer = values => {
    if (!values) return null;
    const b = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, b);
    gl.bufferData(gl.ARRAY_BUFFER, values instanceof Float32Array ? values : new Float32Array(values), gl.STATIC_DRAW);
    return b;
  };
  return { count: positions.length / 3, buffers: [buffer(positions), buffer(normals), buffer(colours), buffer(uvs)] };
}

function v3Draw(mesh, place) {
  const { gl, uniform } = V3.gl;
  mesh.buffers.forEach((b, i) => {
    if (!b) { gl.disableVertexAttribArray(i); return; }
    gl.bindBuffer(gl.ARRAY_BUFFER, b);
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i, i === 3 ? 2 : 3, gl.FLOAT, false, 0, 0);
  });
  gl.uniformMatrix4fv(uniform.place, false, place);
  gl.drawArrays(gl.TRIANGLES, 0, mesh.count);
}

function v3Free(mesh) {
  for (const b of mesh?.buffers || []) if (b) V3.gl.gl.deleteBuffer(b);
}

async function openView3d() {
  if (!S.state.brd) { toast('There is no board to show yet.', true); return; }
  cancel();
  closePreview();
  const panel = $('#view3d');
  if (panel.classList.contains('hidden')) {
    panel.classList.remove('hidden');
    // Nothing of an earlier board is left on show while this one is made.
    $('#v3bar').innerHTML = '<span class="spacer"></span><button class="btn primary" data-v3="close">Back to the board</button>';
    for (const c of [$('#v3canvas'), $('#v3labels')]) c.width = c.width;
  }
  if (!v3Graphics()) { closeView3d(); toast('This computer’s graphics cannot draw the 3D view.', true); return; }
  v3Progress('Drawing the board…');
  // Let the window show that before the work starts.
  await new Promise(done => requestAnimationFrame(() => setTimeout(done)));
  let flat, solid;
  try {
    flat = await call('board_preview');
    solid = await call('board_3d');
  } catch (e) { closeView3d(); toast(String(e), true); return; }
  // Closed again while it was being made.
  if (panel.classList.contains('hidden')) return;
  V3.data = flat;
  V3.model = solid;
  V3.picked = null;
  v3Scene();
  [V3.yaw, V3.tilt] = V3_VIEWS.angle;
  v3Controls();
  v3Fit();
  v3ReadModels();
}

// The parts again, after models have arrived or been changed, keeping the way
// the board is seen.
async function v3Reload() {
  if (!V3.data) return;
  try { V3.model = await call('board_3d'); } catch (e) { toast(String(e), true); return; }
  V3.failed.clear();
  v3Parts();
  v3Controls();
  v3Paint();
  v3Editor();
  v3ReadModels();
}

function closeView3d() {
  $('#view3d').classList.add('hidden');
  V3.editing = false;
  $('#v3edit').classList.add('hidden');
  v3Discard();
  V3.data = V3.model = null;
  v3Progress();
}

// What the 3D window is busy with, in words and, when known, how far along.
function v3Progress(text, share) {
  const box = $('#v3load');
  box.classList.toggle('hidden', !text);
  if (!text) return;
  box.querySelector('.dltext').textContent = text;
  const bar = box.querySelector('.dlbar');
  bar.classList.toggle('unknown', share === undefined);
  bar.firstElementChild.style.width = share === undefined ? '' : `${Math.round(share * 100)}%`;
}

// How far the part models have got. They are all files kept on this computer.
function v3Reading() {
  if (!V3.data || !V3.scene) return;
  if (!V3.reading.size) return v3Progress();
  const { total, done } = V3.batch;
  // The reader takes them in the order they were asked for.
  const key = V3.reading.values().next().value;
  const names = V3.scene.models.filter(m => m.key === key).map(m => m.name);
  const now = names.length ? ` · now ${names.slice(0, 3).join(', ')}${names.length > 3 ? '…' : ''}` : '';
  // The first one takes longest, so the bar slides until there is a count to show.
  v3Progress(`Loading part models saved on this computer: ${done} of ${total}${now}`, done ? done / total : undefined);
}

function v3DiscardParts() {
  V3.scene?.blocks.forEach(b => v3Free(b.mesh));
}

function v3Discard() {
  const s = V3.scene;
  if (!s) return;
  for (const face of [s.top, s.bottom]) { v3Free(face.mesh); V3.gl.gl.deleteTexture(face.texture); }
  v3Free(s.walls);
  v3DiscardParts();
  V3.scene = null;
}

// A picture of one face of the board, clear outside the outline and in holes.
function v3Face(side, bounds) {
  const [x0, y0, bw, bh] = bounds, { gl, mipmaps } = V3.gl;
  const limit = Math.min(4096, gl.getParameter(gl.MAX_TEXTURE_SIZE));
  const k = Math.min(40, limit / Math.max(bw, bh)), w = Math.floor(bw * k), h = Math.floor(bh * k);
  const before = [PV.data, PV.side, PV.view];
  PV.data = V3.data;
  PV.side = side;
  PV.models = {};
  PV.view = { x: x0 + bw / 2, y: y0 + bh / 2, k };
  V3.background = previewColour('backgroundcolor');
  V3.substrate = previewColour('substratecolor');
  previewRender(w, h, 1);
  const c = document.createElement('canvas');
  c.width = w;
  c.height = h;
  const ctx = c.getContext('2d');
  ctx.drawImage(PV.sheet, 0, 0);
  // Cut away what is not board: beyond the edge, and in holes and slots.
  const flip = side === 'bottom' ? -1 : 1, board = new Path2D();
  for (const ring of V3.model.walls) {
    for (let i = 0; i < ring.length; i += 3) board[i ? 'lineTo' : 'moveTo'](ring[i], ring[i + 1]);
    board.closePath();
  }
  ctx.setTransform(flip * k, 0, 0, -k, w / 2 - flip * k * PV.view.x, h / 2 + k * PV.view.y);
  ctx.globalCompositeOperation = 'destination-in';
  if (V3.model.walls.length) ctx.fill(board, 'evenodd');
  else ctx.fill(previewModel(side).board, 'evenodd');
  [PV.data, PV.side, PV.view] = before;
  PV.models = {};
  PV.buffers = {};
  PV.shown = null;
  PV.sheet.width = PV.sheet.height = 0;

  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, c);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  if (mipmaps) gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, mipmaps ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR);

  // Two triangles carrying the picture; the underside's runs right to left.
  const z = side === 'top' ? V3.model.thickness : 0;
  const positions = [], uvs = [], normals = [];
  for (const [u, v] of [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]]) {
    const x = x0 + u * bw, y = y0 + v * bh;
    positions.push(x, y, z);
    normals.push(0, 0, 1);
    uvs.push(side === 'bottom' ? 1 - u : u, 1 - v);
  }
  return { texture, mesh: v3Upload(positions, normals, null, uvs) };
}

// A flat-sided piece between two heights, as triangles.
function v3Prism(out, ring, z0, z1, colour, caps, open) {
  const n = ring.length / 2;
  const add = (x, y, z, normal) => { out.positions.push(x, y, z); out.normals.push(...normal); out.colours.push(...colour); };
  // An open run of points stops at its last one.
  for (let i = 0; i < (open ? n - 1 : n); i++) {
    const j = (i + 1) % n;
    const ax = ring[2 * i], ay = ring[2 * i + 1], bx = ring[2 * j], by = ring[2 * j + 1];
    const l = Math.hypot(bx - ax, by - ay) || 1, normal = [(by - ay) / l, -(bx - ax) / l, 0];
    for (const [x, y, z] of [[ax, ay, z0], [bx, by, z0], [bx, by, z1], [ax, ay, z0], [bx, by, z1], [ax, ay, z1]]) add(x, y, z, normal);
  }
  if (!caps) return;
  // Footprint outlines are convex, so a fan closes each end.
  for (const z of [z0, z1]) {
    for (let i = 1; i < n - 1; i++) {
      for (const p of [0, i, i + 1]) add(ring[2 * p], ring[2 * p + 1], z, [0, 0, 1]);
    }
  }
}

function v3Scene() {
  v3Discard();
  const [x0, y0, x1, y1] = V3.data.bounds;
  V3.centre = [(x0 + x1) / 2, (y0 + y1) / 2];
  const bounds = [x0 - 1, y0 - 1, Math.max(x1 - x0, 1) + 2, Math.max(y1 - y0, 1) + 2];
  const top = v3Face('top', bounds), bottom = v3Face('bottom', bounds);
  const walls = { positions: [], normals: [], colours: [] };
  // Each side of a ring is the board's edge, a plated hole or a bare one.
  const substrate = v3Rgb(V3.substrate), plating = v3Rgb(previewColour('coppercolor'));
  for (const ring of V3.model.walls) {
    for (let i = 0; i < ring.length; i += 3) {
      const j = (i + 3) % ring.length;
      v3Prism(walls, [ring[i], ring[i + 1], ring[j], ring[j + 1]], 0, V3.model.thickness, ring[i + 2] === 1 ? plating : substrate, false, true);
    }
  }
  V3.scene = { top, bottom, walls: v3Upload(walls.positions, walls.normals, walls.colours), blocks: [], models: [] };
  v3Parts();
}

// The blocks and models standing on the board.
function v3Parts() {
  v3DiscardParts();
  V3.scene.blocks = V3.model.parts.map(p => {
    const out = { positions: [], normals: [], colours: [] };
    v3Prism(out, p.ring, p.z0, p.z1, v3Rgb(V3_COLOURS[p.kind] || V3_COLOURS.other), true);
    const xs = p.ring.filter((_, i) => i % 2 === 0), ys = p.ring.filter((_, i) => i % 2);
    return {
      name: p.name, mesh: v3Upload(out.positions, out.normals, out.colours), under: p.z1 <= 0,
      low: [Math.min(...xs), Math.min(...ys), p.z0], high: [Math.max(...xs), Math.max(...ys), p.z1],
    };
  });
  V3.scene.models = V3.model.list.filter(p => p.key).map(p => ({ name: p.name, key: p.key, under: p.place[10] < 0, part: p, place: v3Matrix(p) }));
}

// Where a model goes: turned about X, Y then Z and moved, all in its
// footprint's space, then carried onto the board with the footprint.
function v3Matrix({ place, offset, rotate }) {
  const columns = [[1, 0, 0], [0, 1, 0], [0, 0, 1]].map(axis => v3Turned(rotate, axis));
  const m = new Float32Array(16);
  [...columns, offset].forEach((v, c) => {
    for (let r = 0; r < 3; r++) m[c * 4 + r] = place[r] * v[0] + place[4 + r] * v[1] + place[8 + r] * v[2] + (c === 3 ? place[12 + r] : 0);
  });
  m[15] = 1;
  return m;
}

function v3Turned(rotate, [x, y, z]) {
  const [a, b, c] = rotate.map(d => d * Math.PI / 180);
  [y, z] = [Math.cos(a) * y - Math.sin(a) * z, Math.sin(a) * y + Math.cos(a) * z];
  [z, x] = [Math.cos(b) * z - Math.sin(b) * x, Math.sin(b) * z + Math.cos(b) * x];
  [x, y] = [Math.cos(c) * x - Math.sin(c) * y, Math.sin(c) * x + Math.cos(c) * y];
  return [x, y, z];
}

// The eight corners of a mesh's box, carried by a matrix, as a box again.
function v3Box(mesh, p) {
  const low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity];
  for (let corner = 0; corner < 8; corner++) {
    const from = [0, 1, 2].map(i => (corner >> i & 1 ? mesh.high : mesh.low)[i]);
    for (let i = 0; i < 3; i++) {
      const v = p[i] * from[0] + p[4 + i] * from[1] + p[8 + i] * from[2] + p[12 + i];
      low[i] = Math.min(low[i], v);
      high[i] = Math.max(high[i], v);
    }
  }
  return [low, high];
}

// The box round everything that can be clicked.
function v3Boxes() {
  const out = V3.scene.blocks.map(b => ({ name: b.name, under: b.under, low: b.low, high: b.high, from: b }));
  for (const m of V3.scene.models) {
    const mesh = V3.meshes.get(m.key);
    if (!mesh) continue;
    const [low, high] = v3Box(mesh, m.place);
    out.push({ name: m.name, under: m.under, low, high, from: m });
  }
  return out;
}

// Reads the models not yet turned into triangles, one at a time.
async function v3ReadModels() {
  const wanted = [...new Set(V3.scene.models.map(m => m.key))].filter(k => !V3.meshes.has(k) && !V3.reading.has(k) && !V3.failed.has(k));
  if (!wanted.length) return v3Reading();
  if (!V3.worker) {
    V3.worker = new Worker('mesh-worker.js');
    V3.worker.onmessage = ({ data }) => v3Arrived(data);
    V3.worker.onerror = e => {
      V3.reading.forEach(k => V3.failed.add(k));
      V3.reading.clear();
      V3.worker = null;
      toast(`The 3D model reader did not start: ${e.message}`, true);
      if (V3.data) { v3Controls(); v3Paint(); v3Reading(); }
    };
  }
  V3.batch = V3.reading.size ? { total: V3.batch.total + wanted.length, done: V3.batch.done } : { total: wanted.length, done: 0 };
  wanted.forEach(k => V3.reading.add(k));
  v3Controls();
  v3Reading();
  for (const key of wanted) {
    try { V3.worker.postMessage({ key, text: await call('model_step', { key }) }); }
    catch (e) { v3Arrived({ key, error: String(e) }); }
  }
}

function v3Arrived(data) {
  if (V3.reading.delete(data.key)) V3.batch.done++;
  if (data.error) V3.failed.add(data.key);
  else {
    const mesh = v3Upload(data.positions, data.normals, data.colours);
    mesh.low = data.low;
    mesh.high = data.high;
    V3.meshes.set(data.key, mesh);
  }
  if (!V3.data) return;
  v3Controls();
  v3Moved();
  v3Reading();
}

// Where a point of the board lands on the screen, and which way the eye looks.
function v3Camera(w, h, dpr) {
  const ca = Math.cos(V3.yaw), sa = Math.sin(V3.yaw), ct = Math.cos(V3.tilt), st = Math.sin(V3.tilt);
  const k = V3.k * dpr, mid = V3.model.thickness / 2, [cx, cy] = V3.centre;
  const ox = w / 2 + V3.pan[0] * dpr, oy = h / 2 + V3.pan[1] * dpr;
  // The screen's rightward, upward and toward-the-eye directions.
  const right = [ca, -sa, 0], up = [sa * ct, ca * ct, st], near = [-sa * st, -ca * st, ct];
  return {
    ct, k, ox, oy, mid, right, up, near,
    at(x, y, z) {
      const d = [x - cx, y - cy, z - mid], dot = v => v[0] * d[0] + v[1] * d[1] + v[2] * d[2];
      return [ox + k * dot(right), oy - k * dot(up)];
    },
    matrix() {
      // Deep enough for anything that stands on a board.
      const far = Math.hypot(...V3.data.bounds) + 500;
      const rows = [right.map(v => 2 * k * v / w), up.map(v => 2 * k * v / h), near.map(v => -v / far)];
      const shift = [2 * ox / w - 1, 1 - 2 * oy / h, 0];
      const m = new Float32Array(16);
      rows.forEach((row, r) => {
        row.forEach((v, c) => { m[c * 4 + r] = v; });
        m[12 + r] = shift[r] - (row[0] * cx + row[1] * cy + row[2] * mid);
      });
      m[15] = 1;
      return m;
    },
  };
}

function v3Paint() {
  if (!V3.data || !V3.scene) return;
  const screen = $('#v3canvas'), r = screen.getBoundingClientRect(), dpr = window.devicePixelRatio || 1;
  const w = Math.round(r.width * dpr), h = Math.round(r.height * dpr);
  for (const c of [screen, $('#v3labels')]) if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
  const { gl, uniform } = V3.gl, cam = v3Camera(w, h, dpr), s = V3.scene;
  gl.viewport(0, 0, w, h);
  gl.clearColor(...v3Rgb(V3.background), 1);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.enable(gl.DEPTH_TEST);
  gl.depthFunc(gl.LEQUAL);
  gl.uniformMatrix4fv(uniform.camera, false, cam.matrix());
  const { right, up, near } = cam;
  gl.uniformMatrix3fv(uniform.turn, false, [right[0], up[0], near[0], right[1], up[1], near[1], right[2], up[2], near[2]]);

  const face = cam.ct >= 0 ? s.top : s.bottom;
  gl.uniform1f(uniform.textured, 1);
  gl.uniform1f(uniform.lit, 0);
  gl.bindTexture(gl.TEXTURE_2D, face.texture);
  if (Math.abs(cam.ct) > 0.002) v3Draw(face.mesh, v3Identity());
  gl.uniform1f(uniform.textured, 0);
  gl.uniform1f(uniform.lit, 1);
  gl.uniform1f(uniform.mark, 0);
  v3Draw(s.walls, v3Identity());
  if (V3.showParts) {
    const mark = name => gl.uniform1f(uniform.mark, V3.editing && name === V3.picked ? 1 : 0);
    for (const b of s.blocks) { mark(b.name); v3Draw(b.mesh, v3Identity()); }
    for (const m of s.models) {
      const mesh = V3.meshes.get(m.key);
      if (mesh) { mark(m.name); v3Draw(mesh, m.place); }
    }
  }
  v3Labels(cam, w, h, dpr);
}

// The names on the plain blocks that nothing stands in front of.
function v3Labels(cam, w, h, dpr) {
  const ctx = $('#v3labels').getContext('2d');
  ctx.clearRect(0, 0, w, h);
  if (!V3.showParts || Math.abs(cam.ct) <= 0.25) return;
  const boxes = v3Boxes().map(b => [b.low, b.high, b.from]);
  // Whether a line from the point towards the eye passes through a box.
  const through = (from, [low, high]) => {
    let enter = 0.01, leave = Infinity;
    for (let i = 0; i < 3; i++) {
      const d = cam.near[i] || 1e-9, a = (low[i] - from[i]) / d, b = (high[i] - from[i]) / d;
      enter = Math.max(enter, Math.min(a, b));
      leave = Math.min(leave, Math.max(a, b));
    }
    return enter < leave;
  };
  const size = 11 * dpr;
  ctx.font = `${size}px system-ui, sans-serif`;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillStyle = 'rgba(255,255,255,.85)';
  for (const b of V3.scene.blocks) {
    const z = cam.ct >= 0 ? b.high[2] : b.low[2];
    const corners = [[b.low[0], b.low[1]], [b.high[0], b.low[1]], [b.high[0], b.high[1]], [b.low[0], b.high[1]]].map(c => cam.at(c[0], c[1], z));
    const span = i => Math.max(...corners.map(c => c[i])) - Math.min(...corners.map(c => c[i]));
    if (span(1) <= size * 1.4 || span(0) <= size * 0.65 * b.name.length + 6) continue;
    const middle = [(b.low[0] + b.high[0]) / 2, (b.low[1] + b.high[1]) / 2, z];
    if (!boxes.some(other => other[2] !== b && through(middle, other))) ctx.fillText(b.name, ...cam.at(...middle));
  }
}

// At most one picture for each screen frame.
function v3Moved() {
  if (!V3.frame) V3.frame = requestAnimationFrame(() => { V3.frame = 0; v3Paint(); });
}

function v3Fit() {
  const r = $('#v3canvas').getBoundingClientRect();
  V3.k = 1;
  V3.pan = [0, 0];
  const [x0, y0, x1, y1] = V3.data.bounds;
  const unit = v3Camera(0, 0, 1);
  const corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(c => unit.at(c[0], c[1], unit.mid));
  const span = i => Math.max(...corners.map(c => c[i])) - Math.min(...corners.map(c => c[i]));
  V3.k = Math.max(0.2, Math.min((r.width - 80) / Math.max(span(0), 1), (r.height - 80) / Math.max(span(1), 1)));
  v3Paint();
}

// Zooms about a point of the window, keeping what is under it in place.
function v3Zoom(cx, cy, factor) {
  const r = $('#v3canvas').getBoundingClientRect();
  const px = cx - r.left - r.width / 2, py = cy - r.top - r.height / 2;
  const k = Math.min(300, Math.max(0.5, V3.k * factor)), by = k / V3.k;
  V3.pan = [px - (px - V3.pan[0]) * by, py - (py - V3.pan[1]) * by];
  V3.k = k;
  v3Moved();
}

function v3Turn(yaw, tilt) {
  V3.yaw = yaw;
  V3.tilt = Math.min(Math.PI, Math.max(0, tilt));
  v3Moved();
}

function v3Summary() {
  const [x0, y0, x1, y1] = V3.data.bounds, s = V3.scene;
  const real = s.models.filter(m => V3.meshes.has(m.key)).length;
  const blocks = s.blocks.length + s.models.filter(m => V3.failed.has(m.key)).length;
  const bits = [`${(x1 - x0).toFixed(1)} × ${(y1 - y0).toFixed(1)} × ${V3.model.thickness} mm`];
  if (real) bits.push(`${real} parts with 3D models`);
  if (blocks) bits.push(`${s.blocks.length} as blocks with estimated heights`);
  if (V3.reading.size) bits.push(`reading ${V3.reading.size} model${V3.reading.size === 1 ? '' : 's'}…`);
  if (V3.failed.size) bits.push(`${V3.failed.size} model${V3.failed.size === 1 ? '' : 's'} could not be drawn`);
  return bits.join(' · ');
}

function v3Controls() {
  $('#v3bar').innerHTML = '<div class="seg"><button data-v3view="top">Top</button><button data-v3view="angle">Angled</button><button data-v3view="bottom">Bottom</button></div>'
    + `<label><input type="checkbox" id="v3parts" ${V3.showParts ? 'checked' : ''}> Parts</label>`
    + `<span class="muted">${v3Summary()}</span>`
    + (V3.data.closed ? '' : '<span class="warn">The board outline is not closed</span>')
    + '<span class="spacer"></span><button class="btn" data-v3="save">Save picture…</button><button class="btn" data-v3="edit">Edit models</button><button class="btn" data-v3="models">Autodesk models…</button><button class="btn" data-v3="step">Export STEP…</button><button class="btn primary" data-v3="close">Back to the board</button>';
}

// The board and the names over it, as one picture.
function v3Picture() {
  v3Paint();
  const board = $('#v3canvas'), out = document.createElement('canvas');
  out.width = board.width;
  out.height = board.height;
  const ctx = out.getContext('2d');
  ctx.drawImage(board, 0, 0);
  ctx.drawImage($('#v3labels'), 0, 0);
  return out.toDataURL('image/png').split(',')[1];
}

async function v3Save() {
  const path = await invoke('pick_path', { kind: 'image', name: `${S.state.name}-3d.png` });
  if (!path) return;
  try {
    await invoke('write_image', { path, data: v3Picture() });
    toast('Picture saved.');
  } catch (e) { toast(String(e), true); }
}

async function exportStep() {
  if (!S.state.brd) { toast('There is no board to export yet.', true); return; }
  const path = await invoke('pick_path', { kind: 'step', name: `${S.state.name}.step` });
  if (!path) return;
  try {
    const done = await call('step_export', { path });
    toast(`3D file saved: the board with its copper, ${done.holes} holes and ${done.parts} parts${done.models ? `, ${done.models} with 3D models` : ''}.${done.unmerged ? ` ${done.unmerged} models could not be merged and are blocks.` : ''}`, done.unmerged > 0);
  } catch (e) { toast(String(e), true); }
}

$('#v3bar').addEventListener('click', e => {
  const d = e.target.closest('[data-v3view],[data-v3]')?.dataset;
  if (!d) return;
  if (d.v3view) { [V3.yaw, V3.tilt] = V3_VIEWS[d.v3view]; v3Fit(); }
  else if (d.v3 === 'save') v3Save();
  else if (d.v3 === 'step') exportStep();
  else if (d.v3 === 'models') modelsDialog();
  else if (d.v3 === 'edit') v3Edit(!V3.editing);
  else closeView3d();
});
$('#v3bar').addEventListener('change', e => {
  if (e.target.id === 'v3parts') { V3.showParts = e.target.checked; v3Paint(); }
});

$('#v3canvas').addEventListener('wheel', e => {
  e.preventDefault();
  v3Zoom(e.clientX, e.clientY, wheelFactor(e));
}, { passive: false });
$('#v3canvas').addEventListener('contextmenu', e => e.preventDefault());
$('#v3canvas').addEventListener('pointerdown', e => {
  // Dragging turns the board; with another button or Shift it slides it. A
  // drag that starts on the part being edited moves its model instead.
  const slide = e.button !== 0 || e.shiftKey;
  const part = V3.editing && !slide && Math.abs(Math.cos(V3.tilt)) > 0.25 && v3Picked();
  const move = !!part?.key && v3PartAt(e.clientX, e.clientY) === part.name;
  V3.drag = { x: e.clientX, y: e.clientY, far: 0, slide, move, click: e.button === 0 };
  try { e.target.setPointerCapture(e.pointerId); } catch { /* no live pointer */ }
});
$('#v3canvas').addEventListener('pointermove', e => {
  const d = V3.drag;
  if (!d) return;
  d.far += Math.abs(e.clientX - d.x) + Math.abs(e.clientY - d.y);
  // A shaky click is not a drag; once past that, nothing of the move is lost.
  if (d.far < 4) return;
  const dx = e.clientX - d.x, dy = e.clientY - d.y;
  d.x = e.clientX;
  d.y = e.clientY;
  if (d.move) v3DragPart(dx, dy);
  else if (d.slide) { V3.pan = [V3.pan[0] + dx, V3.pan[1] + dy]; v3Moved(); }
  else v3Turn(V3.yaw + dx * 0.01, V3.tilt - dy * 0.01);
});
for (const end of ['pointerup', 'pointercancel']) {
  $('#v3canvas').addEventListener(end, e => {
    const d = V3.drag;
    V3.drag = null;
    if (!d || end !== 'pointerup') return;
    if (d.far < 4) { if (d.click) v3Click(e.clientX, e.clientY); }
    else if (d.move) v3Keep();
  });
}
window.addEventListener('resize', v3Paint);

// Choosing Schematic, Board, Library or Home leaves either full-window view.
for (const id of ['#viewswitch', '#brand', '#quickfiles']) {
  $(id).addEventListener('click', () => { closePreview(); closeView3d(); });
}
