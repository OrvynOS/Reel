/**
 * Time math for Reel. Every function is pure: the same time in, the same value out, so any frame
 * can be rendered on its own, in any order.
 */

export type Easing = (x: number) => number;

export const clamp = (x: number, lo = 0, hi = 1) => (x < lo ? lo : x > hi ? hi : x);

const c1 = 1.70158;
const c2 = c1 * 1.525;
const c3 = c1 + 1;
const c4 = (2 * Math.PI) / 3;
const c5 = (2 * Math.PI) / 4.5;

function bounceOut(x: number) {
  const n = 7.5625;
  const d = 2.75;
  if (x < 1 / d) return n * x * x;
  if (x < 2 / d) return n * (x -= 1.5 / d) * x + 0.75;
  if (x < 2.5 / d) return n * (x -= 2.25 / d) * x + 0.9375;
  return n * (x -= 2.625 / d) * x + 0.984375;
}

/** Cubic Bézier easing (like CSS cubic-bezier(x1, y1, x2, y2)), solved by Newton's method with a bisection fallback. */
export function bezier(x1: number, y1: number, x2: number, y2: number): Easing {
  const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx;
  const cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
  const sx = (t: number) => ((ax * t + bx) * t + cx) * t;
  const sy = (t: number) => ((ay * t + by) * t + cy) * t;
  const dx = (t: number) => (3 * ax * t + 2 * bx) * t + cx;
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

/** Easing curves: x in [0, 1] → progress (may overshoot for back/elastic). */
export const ease = {
  linear: (x: number) => x,
  inQuad: (x: number) => x * x,
  outQuad: (x: number) => 1 - (1 - x) * (1 - x),
  inOutQuad: (x: number) => (x < 0.5 ? 2 * x * x : 1 - (-2 * x + 2) ** 2 / 2),
  inCubic: (x: number) => x ** 3,
  outCubic: (x: number) => 1 - (1 - x) ** 3,
  inOutCubic: (x: number) => (x < 0.5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2),
  inQuart: (x: number) => x ** 4,
  outQuart: (x: number) => 1 - (1 - x) ** 4,
  inOutQuart: (x: number) => (x < 0.5 ? 8 * x ** 4 : 1 - (-2 * x + 2) ** 4 / 2),
  inExpo: (x: number) => (x === 0 ? 0 : 2 ** (10 * x - 10)),
  outExpo: (x: number) => (x === 1 ? 1 : 1 - 2 ** (-10 * x)),
  inOutExpo: (x: number) => (x === 0 ? 0 : x === 1 ? 1 : x < 0.5 ? 2 ** (20 * x - 10) / 2 : (2 - 2 ** (-20 * x + 10)) / 2),
  inSine: (x: number) => 1 - Math.cos((x * Math.PI) / 2),
  outSine: (x: number) => Math.sin((x * Math.PI) / 2),
  inOutSine: (x: number) => -(Math.cos(Math.PI * x) - 1) / 2,
  inCirc: (x: number) => 1 - Math.sqrt(1 - x * x),
  outCirc: (x: number) => Math.sqrt(1 - (x - 1) ** 2),
  inBack: (x: number) => c3 * x ** 3 - c1 * x * x,
  outBack: (x: number) => 1 + c3 * (x - 1) ** 3 + c1 * (x - 1) ** 2,
  inOutBack: (x: number) => (x < 0.5 ? ((2 * x) ** 2 * ((c2 + 1) * 2 * x - c2)) / 2 : ((2 * x - 2) ** 2 * ((c2 + 1) * (x * 2 - 2) + c2) + 2) / 2),
  outElastic: (x: number) => (x === 0 ? 0 : x === 1 ? 1 : 2 ** (-10 * x) * Math.sin((x * 10 - 0.75) * c4) + 1),
  inOutElastic: (x: number) =>
    x === 0 ? 0 : x === 1 ? 1 : x < 0.5 ? -(2 ** (20 * x - 10) * Math.sin((20 * x - 11.125) * c5)) / 2 : (2 ** (-20 * x + 10) * Math.sin((20 * x - 11.125) * c5)) / 2 + 1,
  outBounce: bounceOut,
  inBounce: (x: number) => 1 - bounceOut(1 - x),
  /** CSS's "ease". */
  css: bezier(0.25, 0.1, 0.25, 1),
  /** A soft, natural default for UI motion. */
  smooth: bezier(0.22, 1, 0.36, 1),
  /** Ease in and out, e.g. a camera move. */
  glide: bezier(0.65, 0, 0.35, 1),
  /** Hold at 0 until `at`, then jump to 1. */
  step: (at = 0.5) => (x: number) => (x < at ? 0 : 1),
  bezier,
};

export interface TweenOptions {
  ease?: Easing;
  /** Keep the value inside the output range before/after the window (default true). */
  clamp?: boolean;
}

/**
 * Map time `t` from the window [t0, t1] onto [from, to] with an easing.
 * tween(t, [0, 1], [0, 100]) → 0 at t ≤ 0, 50 at t = 0.5 (linear), 100 at t ≥ 1.
 */
export function tween(t: number, [t0, t1]: readonly [number, number], [from, to]: readonly [number, number], opts: TweenOptions = {}) {
  const span = t1 - t0;
  let x = span === 0 ? (t >= t1 ? 1 : 0) : (t - t0) / span;
  if (opts.clamp !== false) x = clamp(x);
  return from + (to - from) * (opts.ease ?? ease.linear)(x);
}

/** Progress 0 → 1 across [t0, t1], eased. */
export const progress = (t: number, t0: number, t1: number, e: Easing = ease.linear) => e(clamp(t1 === t0 ? (t >= t1 ? 1 : 0) : (t - t0) / (t1 - t0)));

export interface SpringOptions {
  /** Seconds since the spring started. */
  t: number;
  from?: number;
  to?: number;
  stiffness?: number;
  damping?: number;
  mass?: number;
  /** Initial velocity, in units per second. */
  velocity?: number;
}

/**
 * A damped spring, solved exactly (no stepping), so its value at any time is the same whichever
 * frames were rendered before. Under-, critically and over-damped.
 */
export function spring({ t, from = 0, to = 1, stiffness = 170, damping = 26, mass = 1, velocity = 0 }: SpringOptions) {
  if (t <= 0) return from;
  const delta = from - to;
  const w0 = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  const v0 = -velocity;
  let x: number;
  if (zeta < 1) {
    const wd = w0 * Math.sqrt(1 - zeta * zeta);
    x = Math.exp(-zeta * w0 * t) * (delta * Math.cos(wd * t) + ((zeta * w0 * delta + v0) / wd) * Math.sin(wd * t));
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

/** About how long a spring takes to settle within `tolerance` of its target (for timing scenes). */
export function springDuration(opts: Omit<SpringOptions, "t">, tolerance = 0.001) {
  const span = Math.abs((opts.to ?? 1) - (opts.from ?? 0)) || 1;
  let settledAt = 0;
  for (let t = 0; t <= 20; t += 1 / 240) {
    if (Math.abs(spring({ ...opts, t }) - (opts.to ?? 1)) > tolerance * span) settledAt = t;
  }
  return settledAt;
}

/**
 * Keyframes: { time: value }. Values between keys are interpolated, eased per segment with
 * `ease` (one easing, or one per segment). Before the first key and after the last, they hold.
 */
export function keys(t: number, frames: Record<number, number>, opts: { ease?: Easing | Easing[] } = {}) {
  const times = Object.keys(frames).map(Number).sort((a, b) => a - b);
  if (!times.length) return 0;
  if (t <= times[0]) return frames[times[0]];
  if (t >= times[times.length - 1]) return frames[times[times.length - 1]];
  let i = 0;
  while (t > times[i + 1]) i++;
  const e = Array.isArray(opts.ease) ? (opts.ease[i] ?? ease.linear) : (opts.ease ?? ease.linear);
  return tween(t, [times[i], times[i + 1]], [frames[times[i]], frames[times[i + 1]]], { ease: e });
}

/** Offset for item `i` of a staggered group: start times spaced by `each`, optionally from the centre or end. */
export function stagger(i: number, each: number, opts: { count?: number; from?: "start" | "center" | "end" } = {}) {
  const n = opts.count ?? 0;
  if (opts.from === "end" && n) return (n - 1 - i) * each;
  if (opts.from === "center" && n) return Math.abs(i - (n - 1) / 2) * each;
  return i * each;
}

function parseColor(c: string): [number, number, number, number] {
  const s = c.trim();
  if (s.startsWith("#")) {
    let h = s.slice(1);
    if (h.length === 3 || h.length === 4) h = [...h].map((x) => x + x).join("");
    const n = parseInt(h.slice(0, 6), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, h.length === 8 ? parseInt(h.slice(6), 16) / 255 : 1];
  }
  const m = s.match(/rgba?\(([^)]+)\)/);
  if (m) {
    const p = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
    return [p[0], p[1], p[2], p[3] ?? 1];
  }
  throw new Error(`Reel can mix #hex and rgb() colours, not "${c}"`);
}

/** Blend two colours (#hex or rgb()) at amount 0 → 1, in linear light so midpoints don't go muddy. */
export function mix(a: string, b: string, amount: number) {
  const [r1, g1, b1, a1] = parseColor(a);
  const [r2, g2, b2, a2] = parseColor(b);
  const x = clamp(amount);
  const lin = (v: number) => (v / 255) ** 2.2;
  const out = (v1: number, v2: number) => Math.round(((lin(v1) + (lin(v2) - lin(v1)) * x) ** (1 / 2.2)) * 255);
  return `rgba(${out(r1, r2)}, ${out(g1, g2)}, ${out(b1, b2)}, ${+(a1 + (a2 - a1) * x).toFixed(3)})`;
}

/** Repeat `period` seconds forever: loop(t, 2) goes 0 → 2, 0 → 2… */
export const loop = (t: number, period: number) => (period > 0 ? ((t % period) + period) % period : 0);

/** Back and forth: 0 → period → 0. */
export const pingpong = (t: number, period: number) => {
  const x = loop(t, period * 2);
  return x <= period ? x : period * 2 - x;
};

/** Deterministic pseudo-random in [0, 1) for a seed (same seed, same number, every frame). */
export function random(seed: number | string) {
  let h = 2166136261;
  for (const ch of String(seed)) h = Math.imul(h ^ ch.charCodeAt(0), 16777619);
  h += 0x6d2b79f5;
  let r = Math.imul(h ^ (h >>> 15), 1 | h);
  r ^= r + Math.imul(r ^ (r >>> 7), 61 | r);
  return ((r ^ (r >>> 14)) >>> 0) / 4294967296;
}

/** Smooth 1-D noise (value noise) for organic drift: same t and seed, same value. */
export function noise(t: number, seed = 0) {
  const i = Math.floor(t);
  const f = t - i;
  const u = f * f * (3 - 2 * f);
  const a = random(`${seed}:${i}`) * 2 - 1;
  const b = random(`${seed}:${i + 1}`) * 2 - 1;
  return a + (b - a) * u;
}
