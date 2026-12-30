// Drawing: turns the list of shapes from the design core into pixels.
'use strict';

const LIGHT = { '#c8c8c8': '#565c66', '#3ddc97': '#0d9466', '#c8c832': '#86860c', '#eec643': '#a57d00', '#ffba08': '#b07c00' };
const BOTTOM_SIDE = [52, 36, 34, 32, 30, 28, 26, 24, 22, 42, 40, 38];
// How far the rest of the drawing is faded behind a highlight.
const VEIL = 0.7;

function rank(l) {
  if (BOTTOM_SIDE.includes(l)) return 1;
  if (l === 16) return 3;
  if (l >= 2 && l <= 15) return 20 - l / 2;
  if (l === 1) return 25;
  if (l === 17) return 27;
  if (l === 18) return 28;
  if (l === 45) return 29;
  if (l === 19) return 60;
  if (l === 20) return 45;
  if (l === 91) return 35;
  if (l === 200) return 50;
  return 40;
}

class Painter {
  // With `gpu`, shapes are drawn by the graphics chip.
  constructor(canvas, gpu = null) {
    this.gpu = gpu;
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d');
    this.view = { x: 0, y: 0, k: 6 };
    this.layers = new Map();
    this.scene = [];
    this.batches = [];
    this.buffer = document.createElement('canvas');
    // The finished drawing is kept, so moving the pointer or panning stays quick.
    this.cache = document.createElement('canvas');
    this.shown = null;
    this.stamp = 0;
    this.settle = 0;
    this.light = false;
  }

  size() {
    const r = this.canvas.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(r.width * dpr));
    const h = Math.max(1, Math.round(r.height * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    return { w: r.width, h: r.height, dpr };
  }

  toWorld(px, py) {
    const s = this.size();
    return [this.view.x + (px - s.w / 2) / this.view.k, this.view.y - (py - s.h / 2) / this.view.k];
  }

  color(l) {
    const c = this.layers.get(l)?.color ?? (l === 200 ? '#8f97a8' : l === 45 ? '#000000' : '#999999');
    return this.light ? (LIGHT[c] || c) : c;
  }

  visible(l) {
    return l === 200 || l === 45 || (this.layers.get(l)?.visible ?? true);
  }

  setLayers(list) {
    this.layers = new Map(list.map(l => [l.n, l]));
    this.stamp++;
  }

  // Shapes with the same look are merged into one path, so big boards stay quick.
  setScene(prims) {
    this.scene = prims;
    this.stamp++;
    const groups = new Map();
    for (const pr of prims) {
      if (pr.k === 'g' || pr.k === 'h') continue;
      const key = `${pr.l}|${pr.k === 'p' ? 'p' : 'l'}|${pr.w}|${pr.k === 't' ? 't' : ''}`;
      let g = groups.get(key);
      if (!g) groups.set(key, g = { l: pr.l, fill: pr.k === 'p', text: pr.k === 't', w: pr.w, path: new Path2D(), shapes: [] });
      addPath(g.path, pr.p, g.fill);
      g.shapes.push([pr.w, pr.p, g.fill]);
    }
    this.forget();
    this.batches = [...groups.values()].sort((a, b) => rank(a.l) - rank(b.l) || (a.text - b.text));
    this.holes = prims.filter(p => p.k === 'h');
    this.pours = prims.filter(p => p.k === 'g').sort((a, b) => rank(a.l) - rank(b.l));
  }

  // Frees what the graphics chip holds of the last scene.
  forget() {
    for (const set of [...this.batches, ...(this.pours || [])]) {
      if (set.mesh) this.gpu?.free(set.mesh);
      if (set.edge) this.gpu?.free(set.edge);
      set.mesh = set.edge = null;
    }
    if (this.holeMesh) this.gpu?.free(this.holeMesh);
    this.holeMesh = null;
    this.forgetLit();
  }

  forgetLit() {
    for (const set of this.lit?.sets || []) if (set.mesh) this.gpu?.free(set.mesh);
    if (this.lit) this.lit.sets = null;
  }

  // What to show bright while the rest of the drawing is dimmed, or null:
  // {ids, pads: [{l, w, p}], keeps(x, y, name)}.
  setLit(lit) {
    this.forgetLit();
    this.lit = lit;
    this.stamp++;
  }

  litSets() {
    const lit = this.lit;
    if (lit.sets) return lit.sets;
    const layers = new Map();
    const add = (l, shape) => {
      if (!layers.has(l)) layers.set(l, { l, shapes: [] });
      layers.get(l).shapes.push(shape);
    };
    for (const pr of this.scene) if (lit.ids.has(pr.o) && pr.k !== 'g' && pr.k !== 'h') add(pr.l, [pr.w, pr.p, pr.k === 'p']);
    for (const pad of lit.pads) add(pad.l, [pad.w, pad.p, true]);
    return lit.sets = [...layers.values()].sort((a, b) => rank(a.l) - rank(b.l));
  }

  // A layer's colour, made to stand out from the dimmed drawing.
  litColour(l) {
    const to = this.light ? 0 : 1;
    return `rgb(${rgbOf(this.color(l)).map(v => Math.round((v + (to - v) * 0.3) * 255)).join(',')})`;
  }

  background() {
    return getComputedStyle(this.canvas).getPropertyValue('--canvas').trim();
  }

  paintLit(ctx, s) {
    const [x0, y1] = this.toWorld(0, 0), [x1, y0] = this.toWorld(s.w, s.h), min = 1 / this.view.k;
    ctx.globalAlpha = VEIL;
    ctx.fillStyle = this.background();
    ctx.fillRect(x0, y0, x1 - x0, y1 - y0);
    ctx.globalAlpha = 1;
    for (const pr of this.pours || []) if (this.lit.ids.has(pr.o) && this.visible(pr.l)) this.drawPour(ctx, s, pr);
    for (const set of this.litSets()) {
      if (!this.visible(set.l)) continue;
      ctx.strokeStyle = ctx.fillStyle = this.litColour(set.l);
      for (const [w, p, solid] of set.shapes) {
        const path = new Path2D();
        // A round pad is a single point with a width.
        if (p.length === 2) {
          path.arc(p[0], p[1], w / 2, 0, Math.PI * 2);
          ctx.fill(path);
          continue;
        }
        addPath(path, p, solid);
        if (solid) ctx.fill(path);
        if (!solid || w > 0) {
          ctx.lineWidth = Math.max(w, min);
          ctx.stroke(path);
        }
      }
    }
    ctx.fillStyle = this.background();
    for (const h of this.holes || []) {
      ctx.beginPath();
      ctx.arc(h.p[0], h.p[1], h.w / 2, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  paintLitOnChip() {
    const gpu = this.gpu, min = 1 / this.view.k;
    gpu.cover(rgbOf(this.background()), VEIL);
    for (const pr of this.pours || []) {
      if (!this.lit.ids.has(pr.o) || !this.visible(pr.l)) continue;
      pr.mesh ||= gpu.mesh((pr.rings || []).map(ring => [0, ring, true]));
      gpu.fill(pr.mesh, rgbOf(this.color(pr.l)), 0.42);
    }
    for (const set of this.litSets()) {
      if (!this.visible(set.l)) continue;
      set.mesh ||= gpu.mesh(set.shapes);
      const colour = rgbOf(this.litColour(set.l));
      gpu.fill(set.mesh, colour, 1);
      gpu.stroke(set.mesh, colour, 1, min);
    }
    if (this.holeMesh) gpu.stroke(this.holeMesh, rgbOf(this.background()));
  }

  get onChip() {
    return !!this.gpu && !this.gpu.lost;
  }

  bounds() {
    let b = null;
    for (const pr of this.scene) {
      if (!this.visible(pr.l)) continue;
      for (let i = 0; i < pr.p.length; i += 2) {
        const x = pr.p[i], y = pr.p[i + 1];
        if (!b) b = [x, y, x, y];
        else { b[0] = Math.min(b[0], x); b[1] = Math.min(b[1], y); b[2] = Math.max(b[2], x); b[3] = Math.max(b[3], y); }
      }
    }
    return b;
  }

  fit(box = this.bounds(), pad = 60) {
    const s = this.size();
    if (!box) { this.view = { x: 30, y: 20, k: Math.min(s.w / 140, s.h / 100) }; return; }
    const w = Math.max(box[2] - box[0], 5), h = Math.max(box[3] - box[1], 5);
    this.view.k = Math.min(Math.max(s.w - 2 * pad, 50) / w, Math.max(s.h - 2 * pad, 50) / h, 60);
    this.view.x = (box[0] + box[2]) / 2;
    this.view.y = (box[1] + box[3]) / 2;
  }

  zoomAt(px, py, factor) {
    const before = this.toWorld(px, py);
    this.view.k = Math.min(600, Math.max(0.4, this.view.k * factor));
    const after = this.toWorld(px, py);
    this.view.x += before[0] - after[0];
    this.view.y += before[1] - after[1];
  }

  transform(ctx, s) {
    const k = this.view.k * s.dpr;
    ctx.setTransform(k, 0, 0, -k, s.w * s.dpr / 2 - this.view.x * k, s.h * s.dpr / 2 + this.view.y * k);
  }

  drawGrid(ctx, s, grid) {
    const css = getComputedStyle(this.canvas);
    let step = grid;
    while (step * this.view.k < (this.gridMin || 9)) step *= 2;
    const [x0, y1] = this.toWorld(0, 0), [x1, y0] = this.toWorld(s.w, s.h);
    ctx.lineWidth = 1 / (this.view.k * s.dpr);
    const dots = this.gridDots, size = 1.6 / this.view.k;
    if (dots) {
      ctx.fillStyle = css.getPropertyValue('--muted');
      ctx.globalAlpha = 0.6;
      ctx.beginPath();
      for (let x = Math.ceil(x0 / step) * step; x <= x1; x += step) {
        for (let y = Math.ceil(y0 / step) * step; y <= y1; y += step) ctx.rect(x - size / 2, y - size / 2, size, size);
      }
      ctx.fill();
      ctx.globalAlpha = 1;
    }
    for (const [every, color] of dots ? [] : [[1, css.getPropertyValue('--grid')], [10, css.getPropertyValue('--grid-major')]]) {
      const d = step * every;
      ctx.strokeStyle = color;
      ctx.beginPath();
      for (let x = Math.ceil(x0 / d) * d; x <= x1; x += d) { ctx.moveTo(x, y0); ctx.lineTo(x, y1); }
      for (let y = Math.ceil(y0 / d) * d; y <= y1; y += d) { ctx.moveTo(x0, y); ctx.lineTo(x1, y); }
      ctx.stroke();
    }
    // Origin cross.
    const m = 8 / this.view.k;
    ctx.strokeStyle = css.getPropertyValue('--muted');
    ctx.beginPath();
    ctx.moveTo(-m, 0); ctx.lineTo(m, 0); ctx.moveTo(0, -m); ctx.lineTo(0, m);
    ctx.stroke();
  }

  drawPour(ctx, s, pr) {
    const b = this.buffer;
    if (b.width !== this.canvas.width || b.height !== this.canvas.height) {
      b.width = this.canvas.width;
      b.height = this.canvas.height;
    }
    // Only the part of the screen this area covers is worked on.
    const [x0, y0, x1, y1] = pourPaths(pr).box;
    const k = this.view.k * s.dpr, ox = s.w * s.dpr / 2 - this.view.x * k, oy = s.h * s.dpr / 2 + this.view.y * k;
    const left = Math.max(0, Math.floor(ox + x0 * k)), right = Math.min(b.width, Math.ceil(ox + x1 * k));
    const top = Math.max(0, Math.floor(oy - y1 * k)), bottom = Math.min(b.height, Math.ceil(oy - y0 * k));
    if (right <= left || bottom <= top) return;
    const c = b.getContext('2d');
    c.save();
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.beginPath();
    c.rect(left, top, right - left, bottom - top);
    c.clip();
    c.clearRect(left, top, right - left, bottom - top);
    this.transform(c, s);
    c.lineJoin = c.lineCap = 'round';
    paintPour(c, pr, this.color(pr.l));
    c.restore();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = 0.42;
    ctx.drawImage(b, left, top, right - left, bottom - top, left, top, right - left, bottom - top);
    ctx.globalAlpha = 1;
    this.transform(ctx, s);
  }

  // Draws single shapes, used for highlights and things being carried.
  drawPrims(ctx, prims, color) {
    const min = 1 / this.view.k;
    for (const pr of prims) {
      if (!this.visible(pr.l) || pr.k === 'g') continue;
      ctx.strokeStyle = ctx.fillStyle = color || this.color(pr.l);
      if (pr.k === 'h') continue;
      const p = new Path2D();
      addPath(p, pr.p, pr.k === 'p');
      if (pr.k === 'p') ctx.fill(p);
      if (pr.k !== 'p' || pr.w > 0) {
        ctx.lineWidth = Math.max(pr.w, min * 1.2);
        ctx.stroke(p);
      }
    }
  }

  // The finished drawing is kept for when only the pointer moves. On the graphics
  // chip every new view is drawn afresh. Without it, the kept picture is shifted
  // and scaled while the view moves, and a sharp one is made when it rests.
  draw(grid, overlay, moving, again) {
    const s = this.size(), screen = this.ctx;
    const key = `${this.stamp}|${!!this.liftAir}|${this.lifted ? [...this.lifted] : ''}|${grid}|${this.light}|${this.canvas.width}x${this.canvas.height}|${document.documentElement.dataset.theme}`;
    const v = this.view, o = this.shown;
    const same = o && o.key === key && o.x === v.x && o.y === v.y && o.k === v.k;
    if (!same && !(moving && !this.onChip && o && o.key === key)) {
      this.render(s, grid);
      this.shown = { key, x: v.x, y: v.y, k: v.k };
    }
    const from = this.shown;
    const scale = v.k / from.k;
    screen.setTransform(1, 0, 0, 1, 0, 0);
    screen.clearRect(0, 0, this.canvas.width, this.canvas.height);
    const dx = (from.x - v.x) * v.k * s.dpr + this.canvas.width / 2 * (1 - scale);
    const dy = (v.y - from.y) * v.k * s.dpr + this.canvas.height / 2 * (1 - scale);
    screen.drawImage(this.cache, dx, dy, this.canvas.width * scale, this.canvas.height * scale);
    clearTimeout(this.settle);
    if (from.x !== v.x || from.y !== v.y || from.k !== v.k) this.settle = setTimeout(() => again?.(), 140);
    this.transform(screen, s);
    screen.lineJoin = screen.lineCap = 'round';
    overlay?.paint(screen, this);
  }

  render(s, grid) {
    const c = this.cache;
    if (c.width !== this.canvas.width || c.height !== this.canvas.height) {
      c.width = this.canvas.width;
      c.height = this.canvas.height;
    }
    const ctx = c.getContext('2d');
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, c.width, c.height);
    this.transform(ctx, s);
    ctx.lineJoin = ctx.lineCap = 'round';
    if (grid) this.drawGrid(ctx, s, grid);
    if (this.onChip) {
      this.renderOnChip(s);
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.drawImage(this.gpu.canvas, 0, 0);
      if (this.gpu.noWords) this.drawNames(ctx, s, this.lit?.keeps);
      return;
    }
    const min = 1 / this.view.k;
    // A polygon being moved shows no copper.
    for (const pr of this.pours || []) if (this.visible(pr.l) && !this.lifted?.has(pr.o)) this.drawPour(ctx, s, pr);
    let holesDone = false;
    const holes = () => {
      if (holesDone) return;
      holesDone = true;
      ctx.fillStyle = getComputedStyle(this.canvas).getPropertyValue('--canvas');
      for (const h of this.holes || []) {
        ctx.beginPath();
        ctx.arc(h.p[0], h.p[1], h.w / 2, 0, Math.PI * 2);
        ctx.fill();
      }
    };
    for (const b of this.batches) {
      if (rank(b.l) > rank(45)) holes();
      // While parts move, the airwires are drawn on top so they can follow.
      if (!this.visible(b.l) || (b.l === 19 && this.liftAir)) continue;
      // Skip lettering too small to read.
      if (b.text && b.w * this.view.k < 0.04) continue;
      ctx.strokeStyle = ctx.fillStyle = this.color(b.l);
      ctx.globalAlpha = b.l >= 1 && b.l <= 16 ? 0.88 : 1;
      if (b.fill && b.l >= 39 && b.l <= 43) {
        // Keep-out areas are tinted and outlined, so they never pass for copper.
        ctx.globalAlpha = 0.14;
        ctx.fill(b.path);
        ctx.globalAlpha = 0.8;
        ctx.lineWidth = min;
        ctx.stroke(b.path);
        continue;
      }
      if (b.fill) ctx.fill(b.path);
      if (!b.fill || b.w > 0) {
        ctx.lineWidth = Math.max(b.w, b.l === 19 ? min * 0.9 : min);
        ctx.stroke(b.path);
      }
    }
    ctx.globalAlpha = 1;
    holes();
    this.drawNames(ctx, s);
    if (this.lit) {
      this.paintLit(ctx, s);
      this.drawNames(ctx, s, this.lit.keeps);
    }
  }

  // The same picture as `render` paints, drawn by the graphics chip.
  renderOnChip(s) {
    const gpu = this.gpu, k = this.view.k * s.dpr, min = 1 / this.view.k;
    const w = this.canvas.width, h = this.canvas.height;
    gpu.begin(w, h, [k, -k], [s.w * s.dpr / 2 - this.view.x * k, s.h * s.dpr / 2 + this.view.y * k]);
    for (const pr of this.pours || []) {
      if (!this.visible(pr.l) || this.lifted?.has(pr.o)) continue;
      pr.mesh ||= gpu.mesh((pr.rings || []).map(ring => [0, ring, true]));
      gpu.fill(pr.mesh, rgbOf(this.color(pr.l)), 0.42);
    }
    let holesDone = false;
    const holes = () => {
      if (holesDone) return;
      holesDone = true;
      this.holeMesh ||= gpu.mesh((this.holes || []).map(p => [p.w, p.p.slice(0, 2), false]));
      gpu.stroke(this.holeMesh, rgbOf(getComputedStyle(this.canvas).getPropertyValue('--canvas')));
    };
    for (const b of this.batches) {
      if (rank(b.l) > rank(45)) holes();
      if (!this.visible(b.l) || (b.l === 19 && this.liftAir)) continue;
      if (b.text && b.w * this.view.k < 0.04) continue;
      b.mesh ||= gpu.mesh(b.shapes);
      const colour = rgbOf(this.color(b.l)), alpha = b.l >= 1 && b.l <= 16 ? 0.88 : 1;
      if (b.fill && b.l >= 39 && b.l <= 43) {
        gpu.fill(b.mesh, colour, 0.14);
        // Outline every one, whatever its own width.
        b.outline ||= b.shapes.map(([, p]) => [0, [...p, p[0], p[1]], false]);
        b.edge ||= gpu.mesh(b.outline);
        gpu.stroke(b.edge, colour, 0.8, min);
        continue;
      }
      if (b.fill) gpu.fill(b.mesh, colour, alpha);
      if (!b.fill || b.w > 0) gpu.stroke(b.mesh, colour, alpha, b.l === 19 ? min * 0.9 : min);
    }
    holes();
    this.namesOnChip(s);
    if (this.lit) {
      this.paintLitOnChip();
      this.namesOnChip(s, this.lit.keeps);
    }
  }

  // `only` picks which names to write.
  namesOnChip(s, only) {
    if (!this.showNames || !this.names?.length || this.lifted?.size || this.gpu.noWords) return;
    const gpu = this.gpu, k = this.view.k * s.dpr, w = s.w * s.dpr, h = s.h * s.dpr;
    if (gpu.wordsFor !== this.names) {
      const words = this.names.flatMap(n => String(n[3]).split('\n'));
      // A new sheet only when there is a word the one in use lacks.
      if (!gpu.atlas || words.some(word => !gpu.atlas.places.has(word))) gpu.setWords(words);
      gpu.wordsFor = this.names;
    }
    const entries = [];
    for (const [x, y, size, text, layer, angle] of this.names) {
      const px = size * k;
      if (px < 7 || !this.visible(layer) || (only && !only(x, y, String(text)))) continue;
      const sx = w / 2 + (x - this.view.x) * k, sy = h / 2 - (y - this.view.y) * k;
      if (sx < -100 || sy < -100 || sx > w + 100 || sy > h + 100) continue;
      const lines = String(text).split('\n'), f = Math.min(px, 28 * s.dpr);
      lines.forEach((line, i) => entries.push([sx, sy, f, line, (i - (lines.length - 1) / 2) * f * 1.05, -angle * Math.PI / 180]));
    }
    // A huge board has more words than one sheet holds: those in view come first.
    if (entries.some(e => !gpu.atlas.places.has(e[3]))) gpu.setWords(entries.map(e => e[3]));
    if (!gpu.noWords) gpu.words(entries);
  }

  // Pad and track names, once they are large enough to read.
  drawNames(ctx, s, only) {
    if (!this.showNames || !this.names?.length || this.lifted?.size) return;
    const k = this.view.k * s.dpr, w = s.w * s.dpr, h = s.h * s.dpr;
    ctx.save();
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillStyle = '#ffffff';
    ctx.strokeStyle = 'rgba(0,0,0,.7)';
    for (const [x, y, size, text, layer, angle] of this.names) {
      const px = size * k;
      if (px < 7 || !this.visible(layer) || (only && !only(x, y, String(text)))) continue;
      const sx = w / 2 + (x - this.view.x) * k, sy = h / 2 - (y - this.view.y) * k;
      if (sx < -100 || sy < -100 || sx > w + 100 || sy > h + 100) continue;
      ctx.setTransform(1, 0, 0, 1, sx, sy);
      if (angle) ctx.rotate(-angle * Math.PI / 180);
      const lines = String(text).split('\n'), f = Math.min(px, 28 * s.dpr);
      ctx.font = `600 ${f}px system-ui, sans-serif`;
      ctx.lineWidth = f / 6;
      lines.forEach((line, i) => {
        const dy = (i - (lines.length - 1) / 2) * f * 1.05;
        ctx.strokeText(line, 0, dy);
        ctx.fillText(line, 0, dy);
      });
    }
    ctx.restore();
  }
}

function addPath(path, pts, closed) {
  path.moveTo(pts[0], pts[1]);
  for (let i = 2; i < pts.length; i += 2) path.lineTo(pts[i], pts[i + 1]);
  if (closed) { path.closePath(); return; }
  // A round pad is a line of no length, which would not be painted: give it a hair.
  const n = pts.length;
  if (n === 2 || (n === 4 && pts[0] === pts[2] && pts[1] === pts[3])) path.lineTo(pts[0] + 1e-3, pts[1]);
}

// Many shapes joined into as few paths as possible, built once and painted
// often. Filled ones all wind the same way, so where they overlap they add up.
function batch(shapes) {
  const b = { fill: new Path2D(), strokes: new Map(), shapes };
  for (const [width, pts, solid] of shapes) {
    if (solid) addPath(b.fill, turnedLeft(pts), true);
    if (!solid || width > 0) {
      let p = b.strokes.get(width);
      if (!p) b.strokes.set(width, p = new Path2D());
      addPath(p, pts, solid);
    }
  }
  return b;
}

function turnedLeft(pts) {
  let area = 0;
  for (let i = 0, n = pts.length; i < n; i += 2) area += pts[i] * pts[(i + 3) % n] - pts[(i + 2) % n] * pts[i + 1];
  if (area >= 0) return pts;
  const out = [];
  for (let i = pts.length - 2; i >= 0; i -= 2) out.push(pts[i], pts[i + 1]);
  return out;
}

// Paints a batch in the context's current colour.
function paintBatch(ctx, b, thinnest = 0) {
  ctx.fill(b.fill);
  for (const [width, path] of b.strokes) {
    ctx.lineWidth = Math.max(width, thinnest);
    ctx.stroke(path);
  }
}

// The path of one poured polygon's copper.
function pourPaths(pr) {
  if (!pr.paths) {
    // Outer rings and holes wind opposite ways, so one fill does it.
    const copper = new Path2D();
    for (const ring of pr.rings || []) addPath(copper, ring, true);
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (let i = 0; i < pr.p.length; i += 2) {
      x0 = Math.min(x0, pr.p[i]); x1 = Math.max(x1, pr.p[i]);
      y0 = Math.min(y0, pr.p[i + 1]); y1 = Math.max(y1, pr.p[i + 1]);
    }
    pr.paths = { copper, box: [x0 - pr.w, y0 - pr.w, x1 + pr.w, y1 + pr.w] };
  }
  return pr.paths;
}

// Fills one poured polygon on a surface of its own, already set up in board units.
function paintPour(c, pr, colour) {
  c.fillStyle = colour;
  c.fill(pourPaths(pr).copper);
}

// A small fitted picture of a symbol or footprint.
function drawPreview(canvas, prims, layers, light) {
  const p = new Painter(canvas);
  p.light = light;
  p.setLayers(layers);
  p.setScene(prims);
  if (!prims.length) { const s = p.size(); p.ctx.clearRect(0, 0, s.w * s.dpr, s.h * s.dpr); return; }
  p.fit(p.bounds(), 18);
  p.draw(0, null);
}
