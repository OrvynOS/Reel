// src/math.ts
var clamp = (x, lo = 0, hi = 1) => x < lo ? lo : x > hi ? hi : x;
var c1 = 1.70158;
var c2 = c1 * 1.525;
var c3 = c1 + 1;
var c4 = 2 * Math.PI / 3;
var c5 = 2 * Math.PI / 4.5;
function bounceOut(x) {
  const n = 7.5625;
  const d = 2.75;
  if (x < 1 / d) return n * x * x;
  if (x < 2 / d) return n * (x -= 1.5 / d) * x + 0.75;
  if (x < 2.5 / d) return n * (x -= 2.25 / d) * x + 0.9375;
  return n * (x -= 2.625 / d) * x + 0.984375;
}
function bezier(x1, y1, x2, y2) {
  const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx;
  const cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
  const sx = (t) => ((ax * t + bx) * t + cx) * t;
  const sy = (t) => ((ay * t + by) * t + cy) * t;
  const dx = (t) => (3 * ax * t + 2 * bx) * t + cx;
  return (x) => {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    let t = x;
    for (let i = 0; i < 8; i++) {
      const err = sx(t) - x;
      if (Math.abs(err) < 1e-7) return sy(t);
      const d = dx(t);
      if (Math.abs(d) < 1e-6) break;
      t -= err / d;
    }
    let lo = 0, hi = 1;
    t = x;
    for (let i = 0; i < 40; i++) {
      const v = sx(t);
      if (Math.abs(v - x) < 1e-7) break;
      if (v < x) lo = t;
      else hi = t;
      t = (lo + hi) / 2;
    }
    return sy(t);
  };
}
var ease = {
  linear: (x) => x,
  inQuad: (x) => x * x,
  outQuad: (x) => 1 - (1 - x) * (1 - x),
  inOutQuad: (x) => x < 0.5 ? 2 * x * x : 1 - (-2 * x + 2) ** 2 / 2,
  inCubic: (x) => x ** 3,
  outCubic: (x) => 1 - (1 - x) ** 3,
  inOutCubic: (x) => x < 0.5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2,
  inQuart: (x) => x ** 4,
  outQuart: (x) => 1 - (1 - x) ** 4,
  inOutQuart: (x) => x < 0.5 ? 8 * x ** 4 : 1 - (-2 * x + 2) ** 4 / 2,
  inExpo: (x) => x === 0 ? 0 : 2 ** (10 * x - 10),
  outExpo: (x) => x === 1 ? 1 : 1 - 2 ** (-10 * x),
  inOutExpo: (x) => x === 0 ? 0 : x === 1 ? 1 : x < 0.5 ? 2 ** (20 * x - 10) / 2 : (2 - 2 ** (-20 * x + 10)) / 2,
  inSine: (x) => 1 - Math.cos(x * Math.PI / 2),
  outSine: (x) => Math.sin(x * Math.PI / 2),
  inOutSine: (x) => -(Math.cos(Math.PI * x) - 1) / 2,
  inCirc: (x) => 1 - Math.sqrt(1 - x * x),
  outCirc: (x) => Math.sqrt(1 - (x - 1) ** 2),
  inBack: (x) => c3 * x ** 3 - c1 * x * x,
  outBack: (x) => 1 + c3 * (x - 1) ** 3 + c1 * (x - 1) ** 2,
  inOutBack: (x) => x < 0.5 ? (2 * x) ** 2 * ((c2 + 1) * 2 * x - c2) / 2 : ((2 * x - 2) ** 2 * ((c2 + 1) * (x * 2 - 2) + c2) + 2) / 2,
  outElastic: (x) => x === 0 ? 0 : x === 1 ? 1 : 2 ** (-10 * x) * Math.sin((x * 10 - 0.75) * c4) + 1,
  inOutElastic: (x) => x === 0 ? 0 : x === 1 ? 1 : x < 0.5 ? -(2 ** (20 * x - 10) * Math.sin((20 * x - 11.125) * c5)) / 2 : 2 ** (-20 * x + 10) * Math.sin((20 * x - 11.125) * c5) / 2 + 1,
  outBounce: bounceOut,
  inBounce: (x) => 1 - bounceOut(1 - x),
  /** CSS's "ease". */
  css: bezier(0.25, 0.1, 0.25, 1),
  /** A soft, natural default for UI motion. */
  smooth: bezier(0.22, 1, 0.36, 1),
  /** Ease in and out, e.g. a camera move. */
  glide: bezier(0.65, 0, 0.35, 1),
  /** Hold at 0 until `at`, then jump to 1. */
  step: (at = 0.5) => (x) => x < at ? 0 : 1,
  bezier
};
function tween(t, [t0, t1], [from, to], opts = {}) {
  const span = t1 - t0;
  let x = span === 0 ? t >= t1 ? 1 : 0 : (t - t0) / span;
  if (opts.clamp !== false) x = clamp(x);
  return from + (to - from) * (opts.ease ?? ease.linear)(x);
}
var progress = (t, t0, t1, e = ease.linear) => e(clamp(t1 === t0 ? t >= t1 ? 1 : 0 : (t - t0) / (t1 - t0)));
function spring({ t, from = 0, to = 1, stiffness = 170, damping = 26, mass = 1, velocity = 0 }) {
  if (t <= 0) return from;
  const delta = from - to;
  const w0 = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  const v0 = -velocity;
  let x;
  if (zeta < 1) {
    const wd = w0 * Math.sqrt(1 - zeta * zeta);
    x = Math.exp(-zeta * w0 * t) * (delta * Math.cos(wd * t) + (zeta * w0 * delta + v0) / wd * Math.sin(wd * t));
  } else if (zeta === 1) {
    x = Math.exp(-w0 * t) * (delta + (v0 + w0 * delta) * t);
  } else {
    const s = w0 * Math.sqrt(zeta * zeta - 1);
    const r1 = -zeta * w0 + s;
    const r2 = -zeta * w0 - s;
    const b = (v0 - r1 * delta) / (r2 - r1);
    const a = delta - b;
    x = a * Math.exp(r1 * t) + b * Math.exp(r2 * t);
  }
  return to + x;
}
function springDuration(opts, tolerance = 1e-3) {
  const span = Math.abs((opts.to ?? 1) - (opts.from ?? 0)) || 1;
  let settledAt = 0;
  for (let t = 0; t <= 20; t += 1 / 240) {
    if (Math.abs(spring({ ...opts, t }) - (opts.to ?? 1)) > tolerance * span) settledAt = t;
  }
  return settledAt;
}
function keys(t, frames, opts = {}) {
  const times = Object.keys(frames).map(Number).sort((a, b) => a - b);
  if (!times.length) return 0;
  if (t <= times[0]) return frames[times[0]];
  if (t >= times[times.length - 1]) return frames[times[times.length - 1]];
  let i = 0;
  while (t > times[i + 1]) i++;
  const e = Array.isArray(opts.ease) ? opts.ease[i] ?? ease.linear : opts.ease ?? ease.linear;
  return tween(t, [times[i], times[i + 1]], [frames[times[i]], frames[times[i + 1]]], { ease: e });
}
function stagger(i, each, opts = {}) {
  const n = opts.count ?? 0;
  if (opts.from === "end" && n) return (n - 1 - i) * each;
  if (opts.from === "center" && n) return Math.abs(i - (n - 1) / 2) * each;
  return i * each;
}
function parseColor(c) {
  const s = c.trim();
  if (s.startsWith("#")) {
    let h = s.slice(1);
    if (h.length === 3 || h.length === 4) h = [...h].map((x) => x + x).join("");
    const n = parseInt(h.slice(0, 6), 16);
    return [n >> 16 & 255, n >> 8 & 255, n & 255, h.length === 8 ? parseInt(h.slice(6), 16) / 255 : 1];
  }
  const m = s.match(/rgba?\(([^)]+)\)/);
  if (m) {
    const p = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
    return [p[0], p[1], p[2], p[3] ?? 1];
  }
  throw new Error(`Reel can mix #hex and rgb() colours, not "${c}"`);
}
function mix(a, b, amount) {
  const [r1, g1, b1, a1] = parseColor(a);
  const [r2, g2, b2, a2] = parseColor(b);
  const x = clamp(amount);
  const lin = (v) => (v / 255) ** 2.2;
  const out = (v1, v2) => Math.round((lin(v1) + (lin(v2) - lin(v1)) * x) ** (1 / 2.2) * 255);
  return `rgba(${out(r1, r2)}, ${out(g1, g2)}, ${out(b1, b2)}, ${+(a1 + (a2 - a1) * x).toFixed(3)})`;
}
var loop = (t, period) => period > 0 ? (t % period + period) % period : 0;
var pingpong = (t, period) => {
  const x = loop(t, period * 2);
  return x <= period ? x : period * 2 - x;
};
function random(seed) {
  let h = 2166136261;
  for (const ch of String(seed)) h = Math.imul(h ^ ch.charCodeAt(0), 16777619);
  h += 1831565813;
  let r = Math.imul(h ^ h >>> 15, 1 | h);
  r ^= r + Math.imul(r ^ r >>> 7, 61 | r);
  return ((r ^ r >>> 14) >>> 0) / 4294967296;
}
function noise(t, seed = 0) {
  const i = Math.floor(t);
  const f = t - i;
  const u = f * f * (3 - 2 * f);
  const a = random(`${seed}:${i}`) * 2 - 1;
  const b = random(`${seed}:${i + 1}`) * 2 - 1;
  return a + (b - a) * u;
}

// src/reel.ts
var fade = (duration = 0.5, e = ease.inOutSine) => ({ kind: "fade", duration, ease: e });
var slide = (direction = "left", duration = 0.6, e = ease.smooth) => ({ kind: "slide", duration, direction, ease: e });
var wipe = (direction = "right", duration = 0.6, e = ease.glide) => ({ kind: "wipe", duration, direction, ease: e });
var zoom = (duration = 0.6, scale = 0.92, e = ease.smooth) => ({ kind: "zoom", duration, scale, ease: e });
var blur = (duration = 0.5, e = ease.inOutSine) => ({ kind: "blur", duration, ease: e });
var Film = class {
  width;
  height;
  fps;
  background;
  stage;
  clips = [];
  tracks = [];
  cues = [];
  pending = [];
  fixedDuration;
  mounted;
  host;
  constructor(opts) {
    this.width = opts.width;
    this.height = opts.height;
    this.fps = opts.fps ?? 30;
    this.background = opts.background ?? "#000";
    this.fixedDuration = opts.duration;
    this.host = typeof opts.root === "string" ? document.querySelector(opts.root) : opts.root ?? document.body;
    if (!this.host) throw new Error(`Reel: no element matches ${String(opts.root)}`);
    this.stage = document.createElement("div");
    this.stage.className = "reel-stage";
    Object.assign(this.stage.style, { position: "relative", width: `${this.width}px`, height: `${this.height}px`, overflow: "hidden", background: this.background, transformOrigin: "0 0" });
  }
  /** The film's length in seconds. */
  get duration() {
    return this.fixedDuration ?? Math.max(0, ...this.clips.map((c) => c.at + c.spec.for), ...this.cues.map((c) => c.at + c.for));
  }
  get frames() {
    return Math.round(this.duration * this.fps);
  }
  /** Add clips (each `at` defaults to 0). Returns the film, to chain. */
  add(...specs) {
    for (const spec of specs) {
      if (!(spec.for > 0)) throw new Error(`Reel: clip ${spec.name ?? this.clips.length} needs a positive "for" (its length in seconds)`);
      const root = document.createElement("div");
      root.className = `reel-clip${spec.name ? ` reel-${spec.name}` : ""}`;
      Object.assign(root.style, { position: "absolute", inset: "0", visibility: "hidden" });
      this.clips.push({ spec, at: spec.at ?? 0, order: this.clips.length, root, state: void 0 });
    }
    return this;
  }
  /** A soundtrack or sound effect, mixed in by the renderer (and played in the preview). */
  audio(src, opts = {}) {
    this.tracks.push({ src, at: opts.at ?? 0, trim: opts.trim ?? 0, for: opts.for, volume: opts.volume ?? 1, fadeIn: opts.fadeIn ?? 0, fadeOut: opts.fadeOut ?? 0, rate: clamp(opts.rate ?? 1, 0.5, 2) });
    return this;
  }
  /**
   * Captions, drawn on the film and exported by the renderer as .srt and .vtt. `style` is applied
   * to the caption box; `position` is "bottom" (default) or "top".
   */
  captions(cues, opts = {}) {
    this.cues.push(...cues);
    const sorted = [...cues].sort((a, b) => a.at - b.at);
    const end = Math.max(...sorted.map((c) => c.at + c.for));
    this.add({
      name: "captions",
      at: 0,
      for: end,
      layer: opts.layer ?? 1e3,
      setup: (root) => {
        const box = document.createElement("div");
        Object.assign(box.style, {
          position: "absolute",
          left: "50%",
          transform: "translateX(-50%)",
          [opts.position === "top" ? "top" : "bottom"]: `${Math.round(this.height * 0.07)}px`,
          maxWidth: "82%",
          padding: "0.3em 0.6em",
          borderRadius: "0.3em",
          background: "rgba(0,0,0,0.72)",
          color: "#fff",
          font: `600 ${Math.round(this.height * 0.042)}px/1.3 system-ui, sans-serif`,
          textAlign: "center",
          whiteSpace: "pre-wrap",
          ...opts.style
        });
        root.append(box);
        return box;
      },
      draw: (box, { time }) => {
        const cue = sorted.find((c) => time >= c.at && time < c.at + c.for);
        box.style.display = cue ? "block" : "none";
        if (cue && box.textContent !== cue.text) box.textContent = cue.text;
      }
    });
    return this;
  }
  /** Hold rendering until `promise` settles (a font, an image, data). */
  wait(promise) {
    this.pending.push(promise.catch((e) => console.error("Reel: a waited-for promise failed:", e)));
    return promise;
  }
  /** Build every clip and, under the renderer, expose seek() and the metadata. Call once. */
  mount() {
    if (this.mounted) return this.mounted;
    this.host.append(this.stage);
    const ordered = [...this.clips].sort((a, b) => (a.spec.layer ?? 0) - (b.spec.layer ?? 0) || a.order - b.order);
    ordered.forEach((c, i) => {
      c.root.style.zIndex = String(i + 1);
      this.stage.append(c.root);
    });
    this.mounted = (async () => {
      if (document.fonts) this.pending.push(document.fonts.ready);
      for (const c of ordered) c.state = c.spec.setup ? await c.spec.setup(c.root, this) : void 0;
      await Promise.all(this.pending);
      await this.drawAt(0);
    })();
    window.__reel = this.meta();
    window.__reelReady = this.mounted;
    window.seek = (t) => this.seek(t);
    if (!window.__REEL_RENDER__) void this.mounted.then(() => preview(this, this.host));
    return this.mounted;
  }
  meta() {
    return { reel: 1, width: this.width, height: this.height, fps: this.fps, duration: this.duration, frames: this.frames, background: this.background, audio: [...this.tracks], captions: [...this.cues].sort((a, b) => a.at - b.at) };
  }
  /** Draw the film at `time` seconds (after it has mounted). */
  async seek(time) {
    if (this.mounted) await this.mounted.catch(() => void 0);
    return this.drawAt(time);
  }
  async drawAt(time) {
    const frame = Math.round(time * this.fps);
    for (const c of this.clips) {
      const local = time - c.at;
      const active = local >= 0 && local < c.spec.for;
      c.root.style.visibility = active ? "visible" : "hidden";
      if (!active) continue;
      applyTransitions(c.root, c.spec, local, this);
      await c.spec.draw?.(c.state, { t: local, duration: c.spec.for, progress: clamp(local / c.spec.for), time, frame, fps: this.fps, width: this.width, height: this.height });
    }
  }
};
function applyTransitions(root, spec, t, film2) {
  let opacity = 1;
  const transforms = [];
  let clipPath = "none";
  let filter = "none";
  const apply = (tr, phase) => {
    if (!tr) return;
    const p = phase === "enter" ? progress(t, 0, tr.duration, tr.ease) : 1 - progress(t, spec.for - tr.duration, spec.for, tr.ease);
    if (p >= 1) return;
    const away = 1 - p;
    switch (tr.kind) {
      case "fade":
        opacity *= p;
        break;
      case "slide": {
        const d = tr.direction ?? "left";
        const axis = d === "left" || d === "right" ? "X" : "Y";
        const dirSign = d === "left" || d === "up" ? 1 : -1;
        const size = axis === "X" ? film2.width : film2.height;
        transforms.push(`translate${axis}(${(phase === "enter" ? 1 : -1) * dirSign * away * size}px)`);
        break;
      }
      case "wipe": {
        const d = tr.direction ?? "right";
        const hidden = `${(away * 100).toFixed(3)}%`;
        const sides = { right: [0, hidden, 0, 0], left: [0, 0, 0, hidden], down: [0, 0, hidden, 0], up: [hidden, 0, 0, 0] }[d];
        const s = phase === "enter" ? sides : { right: [0, 0, 0, hidden], left: [0, hidden, 0, 0], down: [hidden, 0, 0, 0], up: [0, 0, hidden, 0] }[d];
        clipPath = `inset(${s.join(" ")})`;
        break;
      }
      case "zoom": {
        const from = tr.scale ?? 0.92;
        transforms.push(`scale(${1 + (from - 1) * away})`);
        opacity *= p;
        break;
      }
      case "blur":
        filter = `blur(${(away * 24).toFixed(2)}px)`;
        opacity *= p;
        break;
    }
  };
  apply(spec.enter, "enter");
  apply(spec.exit, "exit");
  root.style.opacity = String(opacity);
  root.style.transform = transforms.join(" ");
  root.style.clipPath = clipPath;
  root.style.filter = filter;
}
var film = (opts) => new Film(opts);
var clip = (spec) => spec;
function series(specs, opts = {}) {
  let at = opts.start ?? 0;
  return specs.map((s, i) => {
    const placed = { ...s, at };
    at += s.for - (i < specs.length - 1 ? opts.overlap ?? 0 : 0);
    return placed;
  });
}
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "style" && v && typeof v === "object") Object.assign(node.style, v);
    else if (k === "class") node.className = String(v);
    else node.setAttribute(k, String(v));
  }
  node.append(...children);
  return node;
}
function split(target, text, by = "words") {
  target.textContent = "";
  const parts = by === "words" ? text.split(/(\s+)/) : [...text];
  const spans = [];
  for (const part of parts) {
    if (/^\s+$/.test(part)) {
      target.append(part);
      continue;
    }
    const s = document.createElement("span");
    s.textContent = part;
    s.style.display = "inline-block";
    s.style.whiteSpace = "pre";
    target.append(s);
    spans.push(s);
  }
  return spans;
}
var typewriter = (text, t, cps = 24) => [...text].slice(0, Math.max(0, Math.floor(t * cps))).join("");
function image(src, opts) {
  return clip({
    ...opts,
    setup: async (root) => {
      const img = el("img", { src, style: { width: "100%", height: "100%", objectFit: opts.fit ?? "cover", display: "block" } });
      root.append(img);
      await img.decode().catch(() => console.error(`Reel: image ${src} didn't load`));
      return img;
    }
  });
}
function video(src, opts) {
  const rate = clamp(opts.rate ?? 1, 0.25, 4);
  if (!opts.muted && opts.film) opts.film.audio(src, { at: opts.at ?? 0, trim: opts.trim ?? 0, for: opts.for, volume: opts.volume ?? 1, rate: clamp(rate, 0.5, 2) });
  const style = { width: "100%", height: "100%", objectFit: opts.fit ?? "cover", display: "block" };
  const timeAt = (t) => (opts.trim ?? 0) + t * rate;
  if (window.__REEL_RENDER__) {
    const file = new URL(src, location.href).pathname;
    return clip({
      ...opts,
      setup: (root) => {
        const img = el("img", { alt: "", style });
        root.append(img);
        return img;
      },
      draw: async (img, { t }) => {
        const next = `/_reel/frame?src=${encodeURIComponent(file)}&t=${timeAt(t).toFixed(6)}`;
        if (img.getAttribute("src") === next) return;
        img.src = next;
        await img.decode().catch(() => console.error(`Reel: no frame of ${src} at ${timeAt(t).toFixed(3)}s`));
      }
    });
  }
  return clip({
    ...opts,
    setup: async (root) => {
      const v = el("video", { src, preload: "auto", playsinline: "", style });
      v.muted = true;
      root.append(v);
      await new Promise((resolve) => {
        if (v.readyState >= 2) return resolve();
        v.addEventListener("loadeddata", () => resolve(), { once: true });
        v.addEventListener("error", () => (console.error(`Reel: video ${src} didn't load`), resolve()), { once: true });
      });
      return v;
    },
    draw: async (v, { t }) => {
      const target = timeAt(t);
      if (Math.abs(v.currentTime - target) < 1e-3) return;
      await new Promise((resolve) => {
        v.addEventListener("seeked", () => resolve(), { once: true });
        v.currentTime = Math.min(target, Math.max(0, (v.duration || target) - 1e-3));
        setTimeout(resolve, 1e3);
      });
    }
  });
}
function preview(f, host) {
  const bar = el("div", {
    class: "reel-preview",
    style: { position: "fixed", left: "0", right: "0", bottom: "0", display: "flex", gap: "10px", alignItems: "center", padding: "8px 12px", background: "rgba(10,10,10,0.92)", color: "#eee", font: "12px/1 ui-monospace, monospace", zIndex: "2147483647" }
  });
  const play = el("button", { style: { font: "inherit", padding: "4px 10px", cursor: "pointer" } }, "Play");
  const range = el("input", { type: "range", min: "0", max: String(f.frames), step: "1", value: "0", style: { flex: "1" } });
  const label = el("span", {}, "");
  bar.append(play, range, label);
  document.body.append(bar);
  document.body.style.margin = "0";
  document.body.style.background = "#111";
  const fit = () => {
    const s = Math.min(window.innerWidth / f.width, (window.innerHeight - 44) / f.height, 1);
    f.stage.style.transform = `scale(${s})`;
    host.style.width = `${f.width * s}px`;
    host.style.height = `${f.height * s}px`;
    host.style.margin = "0 auto";
  };
  window.addEventListener("resize", fit);
  fit();
  let frame = 0;
  let playing = false;
  let startedAt = 0;
  let startFrame = 0;
  const sounds = f.meta().audio.map((a) => Object.assign(new Audio(a.src), { volume: clamp(a.volume), playbackRate: a.rate }));
  const show = async (n) => {
    frame = Math.max(0, Math.min(f.frames, n));
    range.value = String(frame);
    label.textContent = `${(frame / f.fps).toFixed(2)}s / ${f.duration.toFixed(2)}s \xB7 frame ${frame}`;
    await f.seek(frame / f.fps);
  };
  const syncSound = () => {
    const t = frame / f.fps;
    f.meta().audio.forEach((a, i) => {
      const s = sounds[i];
      const local = t - a.at;
      if (playing && local >= 0 && (a.for === void 0 || local < a.for)) {
        s.currentTime = a.trim + local * a.rate;
        void s.play().catch(() => void 0);
      } else s.pause();
    });
  };
  const tick = async () => {
    if (!playing) return;
    const n = startFrame + Math.floor((performance.now() - startedAt) / 1e3 * f.fps);
    if (n > f.frames) {
      playing = false;
      play.textContent = "Play";
      syncSound();
      return;
    }
    if (n !== frame) await show(n);
    requestAnimationFrame(tick);
  };
  const toggle = () => {
    playing = !playing;
    play.textContent = playing ? "Pause" : "Play";
    if (playing) {
      if (frame >= f.frames) frame = 0;
      startedAt = performance.now();
      startFrame = frame;
      requestAnimationFrame(tick);
    }
    syncSound();
  };
  play.addEventListener("click", toggle);
  range.addEventListener("input", () => {
    playing = false;
    play.textContent = "Play";
    syncSound();
    void show(Number(range.value));
  });
  window.addEventListener("keydown", (e) => {
    if (e.key === " ") e.preventDefault(), toggle();
    if (e.key === "ArrowRight") void show(frame + (e.shiftKey ? f.fps : 1));
    if (e.key === "ArrowLeft") void show(frame - (e.shiftKey ? f.fps : 1));
  });
  void show(0);
}
export {
  Film,
  bezier,
  blur,
  clamp,
  clip,
  ease,
  el,
  fade,
  film,
  image,
  keys,
  loop,
  mix,
  noise,
  pingpong,
  progress,
  random,
  series,
  slide,
  split,
  spring,
  springDuration,
  stagger,
  tween,
  typewriter,
  video,
  wipe,
  zoom
};
