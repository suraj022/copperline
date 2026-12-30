// Draws on the graphics chip, so that a whole board is redrawn sharp on every
// step of a zoom. Shapes are sent over once, in board units; a new view only
// changes four numbers. Where the chip cannot be used, the callers paint with
// the ordinary canvas instead.
'use strict';

const ROUND = 12; // pieces in each round end of a line
const WORD = 48; // the size names are set at, then scaled by the chip

// The stencil has one bit for "inside the board", one for "open" and six for counting.
const COUNT = 0x3f;

const GPU_HEAD = `#version 300 es
precision highp float;
uniform vec2 scale, offset, viewport;
vec4 place(vec2 px) { return vec4(px / viewport * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0); }
`;

const GPU_PROGRAMS = {
  // A line is a body and two round ends, stretched between its points.
  lines: [`in vec3 corner; in vec2 a, b; in float width; uniform float thinnest;
    void main() {
      vec2 d = b - a; float n = length(d);
      vec2 along = n > 1e-6 ? d / n : vec2(1.0, 0.0), across = vec2(-along.y, along.x);
      vec2 p = mix(a, b, corner.x) + (along * corner.y + across * corner.z) * max(width, thinnest) * 0.5;
      gl_Position = place(p * scale + offset);
    }`, `uniform vec4 colour; out vec4 result; void main() { result = colour; }`],
  areas: [`in vec2 point; void main() { gl_Position = place(point * scale + offset); }`,
    `uniform vec4 colour; out vec4 result; void main() { result = colour; }`],
  words: [`in vec2 corner; in vec2 centre, half_size; in float drop, angle; in vec4 cut; out vec2 at;
    void main() {
      vec2 p = (corner * 2.0 - 1.0) * half_size + vec2(0.0, drop);
      float c = cos(angle), s = sin(angle);
      at = mix(cut.xy, cut.zw, corner);
      gl_Position = place(centre + vec2(c * p.x - s * p.y, s * p.x + c * p.y));
    }`, `uniform sampler2D atlas; in vec2 at; out vec4 result; void main() { result = texture(atlas, at, -0.4); }`],
};

const probe = document.createElement('canvas').getContext('2d');
const colours = new Map();
function rgbOf(css) {
  let c = colours.get(css);
  if (!c) {
    probe.fillStyle = '#000';
    probe.fillStyle = css.trim();
    const v = probe.fillStyle;
    c = v[0] === '#' ? [1, 3, 5].map(i => parseInt(v.slice(i, i + 2), 16) / 255) : v.match(/[\d.]+/g).slice(0, 3).map(n => n / 255);
    colours.set(css, c);
  }
  return c;
}

class Graphics {
  constructor() {
    this.canvas = document.createElement('canvas');
    const gl = this.canvas.getContext('webgl2', { antialias: true, stencil: true, depth: false });
    if (!gl) throw new Error('no WebGL 2');
    this.gl = gl;
    this.lost = false;
    this.canvas.addEventListener('webglcontextlost', () => { this.lost = true; });
    this.programs = {};
    for (const [name, [vertex, fragment]] of Object.entries(GPU_PROGRAMS)) this.programs[name] = this.program(GPU_HEAD + vertex, `#version 300 es\nprecision mediump float;\n${fragment}`);

    // The shape every line is stretched from: which end, then along and across.
    const c = [0, 0, 1, 0, 0, -1, 1, 0, -1, 0, 0, 1, 1, 0, -1, 1, 0, 1];
    for (const [end, from] of [[0, Math.PI / 2], [1, -Math.PI / 2]]) {
      for (let i = 0; i < ROUND; i++) {
        const a = from + Math.PI * i / ROUND, b = from + Math.PI * (i + 1) / ROUND;
        c.push(end, 0, 0, end, Math.cos(a), Math.sin(a), end, Math.cos(b), Math.sin(b));
      }
    }
    this.corners = this.buffer(c);
    this.lineCorners = c.length / 3;
    this.square = this.buffer([0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1]);
    this.atlas = null;
    this.wordBuffer = gl.createBuffer();
  }

  program(vertex, fragment) {
    const gl = this.gl, p = gl.createProgram();
    for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(type);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
      gl.attachShader(p, shader);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
    const uniform = Object.fromEntries(['scale', 'offset', 'viewport', 'thinnest', 'colour', 'atlas'].map(n => [n, gl.getUniformLocation(p, n)]));
    return { p, uniform, at: name => gl.getAttribLocation(p, name) };
  }

  buffer(values) {
    const gl = this.gl, b = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, b);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(values), gl.STATIC_DRAW);
    return b;
  }

  // One attribute of the list being set up; `step` is 1 where it moves on with each copy.
  attribute(program, name, buffer, size, stride, start, step = 0) {
    const gl = this.gl, i = program.at(name);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i, size, gl.FLOAT, false, stride * 4, start * 4);
    gl.vertexAttribDivisor(i, step);
  }

  // Shapes are [width, points, solid]: the outline of a solid one is drawn too
  // when it has a width.
  mesh(shapes) {
    const gl = this.gl, lines = [], areas = [];
    for (const [width, p, solid] of shapes) {
      const n = p.length;
      if (solid) for (let i = 2; i + 3 < n; i += 2) areas.push(p[0], p[1], p[i], p[i + 1], p[i + 2], p[i + 3]);
      if (solid && !(width > 0)) continue;
      if (n === 2) lines.push(p[0], p[1], p[0], p[1], width);
      for (let i = 0; i + 3 < n; i += 2) lines.push(p[i], p[i + 1], p[i + 2], p[i + 3], width);
      if (solid) lines.push(p[n - 2], p[n - 1], p[0], p[1], width);
    }
    const list = (values, count, set) => {
      if (!values.length) return null;
      const array = gl.createVertexArray(), data = this.buffer(values);
      gl.bindVertexArray(array);
      set(data);
      gl.bindVertexArray(null);
      return { array, data, count };
    };
    const program = this.programs.lines;
    return {
      lines: list(lines, lines.length / 5, data => {
        this.attribute(program, 'corner', this.corners, 3, 3, 0);
        this.attribute(program, 'a', data, 2, 5, 0, 1);
        this.attribute(program, 'b', data, 2, 5, 2, 1);
        this.attribute(program, 'width', data, 1, 5, 4, 1);
      }),
      areas: list(areas, areas.length / 2, data => this.attribute(this.programs.areas, 'point', data, 2, 2, 0)),
    };
  }

  free(mesh) {
    for (const part of [mesh?.lines, mesh?.areas]) {
      if (!part) continue;
      this.gl.deleteVertexArray(part.array);
      this.gl.deleteBuffer(part.data);
    }
  }

  // Starts a picture. A board point lands at point * scale + offset, in pixels
  // counted from the top left.
  begin(width, height, scale, offset, background) {
    const gl = this.gl;
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
    }
    this.view = { scale, offset, viewport: [width, height] };
    gl.viewport(0, 0, width, height);
    gl.colorMask(true, true, true, true);
    gl.stencilMask(0xff);
    gl.clearColor(...(background ? [...background, 1] : [0, 0, 0, 0]));
    gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.enable(gl.STENCIL_TEST);
    this.clip(0, 0);
    this.turn = 0;
  }

  // Empties the counting bits of the marks see-through lines have left there.
  tidy() {
    if (!this.turn) return;
    this.gl.stencilMask(COUNT);
    this.gl.clear(this.gl.STENCIL_BUFFER_BIT);
    this.turn = 0;
  }

  // From here on, only where the bits in `mask` read as `ref`.
  clip(ref, mask) {
    this.clipRef = ref;
    this.clipMask = mask;
  }

  use(name, rgb, alpha, thinnest) {
    const gl = this.gl, program = this.programs[name], v = this.view;
    gl.useProgram(program.p);
    gl.uniform2fv(program.uniform.scale, v.scale);
    gl.uniform2fv(program.uniform.offset, v.offset);
    gl.uniform2fv(program.uniform.viewport, v.viewport);
    if (rgb) gl.uniform4f(program.uniform.colour, rgb[0] * alpha, rgb[1] * alpha, rgb[2] * alpha, alpha);
    if (program.uniform.thinnest) gl.uniform1f(program.uniform.thinnest, thinnest || 0);
  }

  drawLines(part) {
    this.gl.bindVertexArray(part.array);
    this.gl.drawArraysInstanced(this.gl.TRIANGLES, 0, this.lineCorners, part.count);
  }

  drawAreas(part) {
    this.gl.bindVertexArray(part.array);
    this.gl.drawArrays(this.gl.TRIANGLES, 0, part.count);
  }

  // Counts how often each point is wound round, in the counting bits.
  wind(part) {
    const gl = this.gl;
    this.tidy();
    gl.colorMask(false, false, false, false);
    gl.stencilMask(COUNT);
    gl.stencilFunc(gl.EQUAL, this.clipRef, this.clipMask);
    gl.stencilOpSeparate(gl.FRONT, gl.KEEP, gl.KEEP, gl.INCR_WRAP);
    gl.stencilOpSeparate(gl.BACK, gl.KEEP, gl.KEEP, gl.DECR_WRAP);
    this.drawAreas(part);
  }

  // The inside of the solid shapes, each point painted once.
  fill(mesh, rgb, alpha = 1) {
    if (!mesh.areas) return;
    const gl = this.gl;
    this.use('areas', rgb, alpha);
    this.wind(mesh.areas);
    gl.colorMask(true, true, true, true);
    gl.stencilFunc(gl.NOTEQUAL, 0, COUNT);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.ZERO);
    this.drawAreas(mesh.areas);
  }

  // The lines. A see-through colour is not built up where they cross: each lot
  // of them leaves its own number behind and passes over points that hold it.
  // (Clearing the stencil after every lot cost a third of the frame.) See-through
  // lines take no clip.
  stroke(mesh, rgb, alpha = 1, thinnest = 0) {
    if (!mesh.lines) return;
    const gl = this.gl, once = alpha < 1;
    this.use('lines', rgb, alpha, thinnest);
    gl.colorMask(true, true, true, true);
    gl.stencilMask(COUNT);
    if (once) {
      if (this.turn === COUNT) this.tidy();
      gl.stencilFunc(gl.NOTEQUAL, ++this.turn, COUNT);
      gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
    } else {
      gl.stencilFunc(gl.EQUAL, this.clipRef, this.clipMask);
      gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
    }
    this.drawLines(mesh.lines);
  }

  // Sets a stencil bit under the shapes without painting them.
  mark(mesh, bit) {
    const gl = this.gl;
    if (mesh.areas) {
      this.use('areas');
      this.wind(mesh.areas);
      gl.stencilMask(bit | COUNT);
      gl.stencilFunc(gl.NOTEQUAL, bit, COUNT);
      gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
      this.drawAreas(mesh.areas);
    }
    if (mesh.lines) {
      this.use('lines');
      gl.colorMask(false, false, false, false);
      gl.stencilMask(bit);
      gl.stencilFunc(gl.ALWAYS, bit, 0xff);
      gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
      this.drawLines(mesh.lines);
    }
  }

  // Sets a bit wherever an odd number of the solid shapes lie: an outline and
  // the cut-outs in it.
  markOdd(mesh, bit) {
    if (!mesh.areas) return;
    const gl = this.gl;
    this.use('areas');
    gl.colorMask(false, false, false, false);
    gl.stencilMask(bit);
    gl.stencilFunc(gl.ALWAYS, 0, 0xff);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.INVERT);
    this.drawAreas(mesh.areas);
  }

  // Paints the whole picture, as far as the clip lets it.
  cover(rgb, alpha = 1) {
    const gl = this.gl, [w, h] = this.view.viewport, view = this.view;
    this.view = { scale: [w, h], offset: [0, 0], viewport: [w, h] };
    this.all ||= this.mesh([[0, [0, 0, 1, 0, 1, 1, 0, 1], true]]);
    this.use('areas', rgb, alpha);
    gl.colorMask(true, true, true, true);
    gl.stencilFunc(gl.EQUAL, this.clipRef, this.clipMask);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
    this.drawAreas(this.all.areas);
    this.view = view;
  }

  // All the words that may be asked for, set side by side on one sheet.
  setWords(list) {
    // A sheet kept in ordinary memory: handing the chip a canvas it drew itself
    // came out as solid black boxes on some graphics drivers.
    const gl = this.gl, sheet = document.createElement('canvas'), ctx = sheet.getContext('2d', { willReadFrequently: true });
    const font = `600 ${WORD}px system-ui, sans-serif`, height = Math.ceil(WORD * 1.4);
    const limit = Math.min(4096, gl.getParameter(gl.MAX_TEXTURE_SIZE));
    ctx.font = font;
    const places = new Map();
    let x = 0, y = 0;
    for (const word of new Set(list)) {
      const width = Math.min(limit, Math.ceil(ctx.measureText(word).width + WORD / 2));
      if (x + width > limit) { x = 0; y += height; }
      if (y + height > limit) break;
      places.set(word, [x, y, width, height]);
      x += width;
    }
    sheet.width = limit;
    sheet.height = Math.max(height, y + height);
    ctx.font = font;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.lineJoin = 'round';
    ctx.lineWidth = WORD / 6;
    ctx.strokeStyle = 'rgba(0,0,0,.7)';
    ctx.fillStyle = '#ffffff';
    for (const [word, [left, top, width]] of places) {
      ctx.strokeText(word, left + width / 2, top + height / 2);
      ctx.fillText(word, left + width / 2, top + height / 2);
    }
    // Every size of the sheet is made here and given its room up front. A chip
    // that made the small ones itself could leave the sheet unfinished, and an
    // unfinished sheet reads as solid black.
    const old = this.atlas, texture = gl.createTexture();
    const levels = Math.floor(Math.log2(Math.max(sheet.width, sheet.height))) + 1;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.texStorage2D(gl.TEXTURE_2D, levels, gl.RGBA8, sheet.width, sheet.height);
    let from = sheet;
    for (let level = 0; level < levels; level++) {
      const w = Math.max(1, sheet.width >> level), h = Math.max(1, sheet.height >> level);
      let small = from, into = ctx;
      if (level) {
        small = document.createElement('canvas');
        small.width = w;
        small.height = h;
        into = small.getContext('2d', { willReadFrequently: true });
        into.drawImage(from, 0, 0, w, h);
        from = small;
      }
      const pixels = new Uint8Array(into.getImageData(0, 0, w, h).data.buffer);
      gl.texSubImage2D(gl.TEXTURE_2D, level, 0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    }
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    this.atlas = { texture, places, size: [sheet.width, sheet.height] };
    // The old sheet goes only now, so that the new one cannot be given its number.
    if (old) gl.deleteTexture(old.texture);
    const first = places.keys().next().value;
    if (first !== undefined && !this.wordsLook(first)) this.noWords = true;
  }

  // Draws one word out of sight, the way the names are drawn, and looks at what
  // came out: some of it inked, its corners clear. Where that fails, the names
  // are written with the ordinary canvas instead.
  wordsLook(word) {
    const gl = this.gl, wide = 32, high = 16, view = this.view;
    const frame = gl.createFramebuffer(), target = gl.createRenderbuffer(), pixels = new Uint8Array(wide * high * 4);
    gl.bindRenderbuffer(gl.RENDERBUFFER, target);
    gl.renderbufferStorage(gl.RENDERBUFFER, gl.RGBA8, wide, high);
    gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, target);
    this.view = { scale: [1, 1], offset: [0, 0], viewport: [wide, high] };
    gl.viewport(0, 0, wide, high);
    gl.disable(gl.STENCIL_TEST);
    gl.disable(gl.BLEND);
    gl.colorMask(true, true, true, true);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const [, , width, height] = this.atlas.places.get(word);
    // As large as fills the small picture.
    this.words([[wide / 2, high / 2, WORD * Math.min(wide / width, high / height), word, 0, 0]]);
    gl.readPixels(0, 0, wide, high, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.deleteFramebuffer(frame);
    gl.deleteRenderbuffer(target);
    this.view = view;
    if (view) gl.viewport(0, 0, ...view.viewport);
    gl.enable(gl.STENCIL_TEST);
    gl.enable(gl.BLEND);
    let inked = 0, clear = 0;
    for (let i = 3; i < pixels.length; i += 4) pixels[i] ? inked++ : clear++;
    return inked > 0 && clear > 0;
  }

  // Each entry is [x, y, size, word, drop, angle], in pixels and radians.
  words(entries) {
    const gl = this.gl, data = [], [w, h] = this.atlas.size;
    for (const [x, y, size, word, drop, angle] of entries) {
      const at = this.atlas.places.get(word);
      if (!at) continue;
      const by = size / WORD / 2;
      data.push(x, y, at[2] * by, at[3] * by, drop, angle, at[0] / w, at[1] / h, (at[0] + at[2]) / w, (at[1] + at[3]) / h);
    }
    if (!data.length) return;
    const program = this.programs.words;
    this.use('words');
    gl.bindVertexArray(null);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.atlas.texture);
    gl.uniform1i(program.uniform.atlas, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.wordBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(data), gl.STREAM_DRAW);
    this.wordList ||= gl.createVertexArray();
    gl.bindVertexArray(this.wordList);
    this.attribute(program, 'corner', this.square, 2, 2, 0);
    this.attribute(program, 'centre', this.wordBuffer, 2, 10, 0, 1);
    this.attribute(program, 'half_size', this.wordBuffer, 2, 10, 2, 1);
    this.attribute(program, 'drop', this.wordBuffer, 1, 10, 4, 1);
    this.attribute(program, 'angle', this.wordBuffer, 1, 10, 5, 1);
    this.attribute(program, 'cut', this.wordBuffer, 4, 10, 6, 1);
    gl.colorMask(true, true, true, true);
    gl.stencilFunc(gl.ALWAYS, 0, 0xff);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
    gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, data.length / 10);
    gl.bindVertexArray(null);
  }
}

const graphics = (() => {
  try { return new Graphics(); } catch (e) { console.warn(e); return null; }
})();
