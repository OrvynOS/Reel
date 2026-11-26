/**
 * Reel: video as a function of time, in the browser.
 *
 * A film is a stage of fixed size and a list of clips. Each clip has a start (`at`), a length
 * (`for`), a DOM root, an optional `setup` (build its elements once) and a `draw` that sets
 * everything from the clip's local time. Nothing depends on what was drawn before, so the
 * renderer can ask for any frame: `seek(t)` hides inactive clips, applies enter/exit transitions
 * and calls each active clip's `draw`.
 *
 * Under the renderer (`window.__REEL_RENDER__`), `mount()` exposes `window.seek` and the film's
 * metadata (`window.__reel`: size, fps, duration, audio tracks, captions). Opened in a browser, it
 * shows a preview player instead: play, scrub, step frames.
 */
import { clamp, ease, progress, type Easing } from "./math";

export interface ClipTime {
  /** Seconds since the clip started. */
  t: number;
  /** The clip's length in seconds. */
  duration: number;
  /** 0 → 1 across the clip. */
  progress: number;
  /** Seconds since the film started. */
  time: number;
  /** Frame number in the film. */
  frame: number;
  fps: number;
  width: number;
  height: number;
}

export interface Transition {
  kind: "fade" | "slide" | "wipe" | "zoom" | "blur";
  duration: number;
  direction?: "left" | "right" | "up" | "down";
  ease?: Easing;
  /** zoom: the scale it starts (enter) or ends (exit) at. */
  scale?: number;
}

export const fade = (duration = 0.5, e: Easing = ease.inOutSine): Transition => ({ kind: "fade", duration, ease: e });
export const slide = (direction: Transition["direction"] = "left", duration = 0.6, e: Easing = ease.smooth): Transition => ({ kind: "slide", duration, direction, ease: e });
export const wipe = (direction: Transition["direction"] = "right", duration = 0.6, e: Easing = ease.glide): Transition => ({ kind: "wipe", duration, direction, ease: e });
export const zoom = (duration = 0.6, scale = 0.92, e: Easing = ease.smooth): Transition => ({ kind: "zoom", duration, scale, ease: e });
export const blur = (duration = 0.5, e: Easing = ease.inOutSine): Transition => ({ kind: "blur", duration, ease: e });

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export interface ClipSpec<S = any> {
  /** Start, in seconds (default 0; `series` sets it). */
  at?: number;
  /** Length, in seconds. */
  for: number;
  name?: string;
  /** Higher layers draw on top (default 0; same layer: later clips on top). */
  layer?: number;
  enter?: Transition;
  exit?: Transition;
  /** Build the clip's elements inside `root` once, before anything is drawn. */
  setup?: (root: HTMLElement, film: Film) => S | Promise<S>;
  /** Set everything from the time. Must depend only on `time` (and `state` from setup). */
  draw?: (state: S, time: ClipTime) => void | Promise<void>;
}

export interface AudioTrack {
  src: string;
  /** Start in the film, seconds. */
  at: number;
  /** Skip this much of the file first. */
  trim: number;
  /** Play this long (default: to the end of the file or film). */
  for?: number;
  volume: number;
  fadeIn: number;
  fadeOut: number;
  /** Playback speed (0.5–2). */
  rate: number;
}

export interface Cue {
  at: number;
  for: number;
  text: string;
}

export interface ReelMeta {
  reel: 1;
  width: number;
  height: number;
  fps: number;
  duration: number;
  frames: number;
  background: string;
  audio: AudioTrack[];
  captions: Cue[];
}

export interface FilmOptions {
  width: number;
  height: number;
  fps?: number;
  /** Total length; default: the end of the last clip. */
  duration?: number;
  background?: string;
  /** Where the stage goes (default document.body). */
  root?: HTMLElement | string;
}

interface Placed {
  spec: ClipSpec;
  at: number;
  order: number;
  root: HTMLElement;
  state: unknown;
}

declare global {
  interface Window {
    __REEL_RENDER__?: boolean;
    __reel?: ReelMeta;
    __reelReady?: Promise<void>;
    seek?: (t: number) => Promise<void>;
  }
}

export class Film {
  readonly width: number;
  readonly height: number;
  readonly fps: number;
  readonly background: string;
  readonly stage: HTMLElement;
  private clips: Placed[] = [];
  private tracks: AudioTrack[] = [];
  private cues: Cue[] = [];
  private pending: Promise<unknown>[] = [];
  private fixedDuration?: number;
  private mounted?: Promise<void>;
  private host: HTMLElement;

  constructor(opts: FilmOptions) {
    this.width = opts.width;
    this.height = opts.height;
    this.fps = opts.fps ?? 30;
    this.background = opts.background ?? "#000";
    this.fixedDuration = opts.duration;
    this.host = typeof opts.root === "string" ? (document.querySelector(opts.root) as HTMLElement) : (opts.root ?? document.body);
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
  add(...specs: ClipSpec[]) {
    for (const spec of specs) {
      if (!(spec.for > 0)) throw new Error(`Reel: clip ${spec.name ?? this.clips.length} needs a positive "for" (its length in seconds)`);
      const root = document.createElement("div");
      root.className = `reel-clip${spec.name ? ` reel-${spec.name}` : ""}`;
      Object.assign(root.style, { position: "absolute", inset: "0", visibility: "hidden" });
      this.clips.push({ spec, at: spec.at ?? 0, order: this.clips.length, root, state: undefined });
    }
    return this;
  }

  /** A soundtrack or sound effect, mixed in by the renderer (and played in the preview). */
  audio(src: string, opts: Partial<Omit<AudioTrack, "src">> = {}) {
    this.tracks.push({ src, at: opts.at ?? 0, trim: opts.trim ?? 0, for: opts.for, volume: opts.volume ?? 1, fadeIn: opts.fadeIn ?? 0, fadeOut: opts.fadeOut ?? 0, rate: clamp(opts.rate ?? 1, 0.5, 2) });
    return this;
  }

  /**
   * Captions, drawn on the film and exported by the renderer as .srt and .vtt. `style` is applied
   * to the caption box; `position` is "bottom" (default) or "top".
   */
  captions(cues: Cue[], opts: { style?: Partial<CSSStyleDeclaration>; position?: "top" | "bottom"; layer?: number } = {}) {
    this.cues.push(...cues);
    const sorted = [...cues].sort((a, b) => a.at - b.at);
    const end = Math.max(...sorted.map((c) => c.at + c.for));
    this.add({
      name: "captions",
      at: 0,
      for: end,
      layer: opts.layer ?? 1000,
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
          ...opts.style,
        } as Partial<CSSStyleDeclaration>);
        root.append(box);
        return box;
      },
      draw: (box: HTMLElement, { time }) => {
        const cue = sorted.find((c) => time >= c.at && time < c.at + c.for);
        box.style.display = cue ? "block" : "none";
        if (cue && box.textContent !== cue.text) box.textContent = cue.text;
      },
    });
    return this;
  }

  /** Hold rendering until `promise` settles (a font, an image, data). */
  wait<T>(promise: Promise<T>) {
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
      for (const c of ordered) c.state = c.spec.setup ? await c.spec.setup(c.root, this) : undefined;
      await Promise.all(this.pending);
      await this.drawAt(0);
    })();
    window.__reel = this.meta();
    window.__reelReady = this.mounted;
    window.seek = (t: number) => this.seek(t);
    if (!window.__REEL_RENDER__) void this.mounted.then(() => preview(this, this.host));
    return this.mounted;
  }

  meta(): ReelMeta {
    return { reel: 1, width: this.width, height: this.height, fps: this.fps, duration: this.duration, frames: this.frames, background: this.background, audio: [...this.tracks], captions: [...this.cues].sort((a, b) => a.at - b.at) };
  }

  /** Draw the film at `time` seconds (after it has mounted). */
  async seek(time: number) {
    if (this.mounted) await this.mounted.catch(() => undefined);
    return this.drawAt(time);
  }

  private async drawAt(time: number) {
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
}

function applyTransitions(root: HTMLElement, spec: ClipSpec, t: number, film: Film) {
  let opacity = 1;
  const transforms: string[] = [];
  let clipPath = "none";
  let filter = "none";
  const apply = (tr: Transition | undefined, phase: "enter" | "exit") => {
    if (!tr) return;
    // 0 = fully out, 1 = fully in.
    const p = phase === "enter" ? progress(t, 0, tr.duration, tr.ease) : 1 - progress(t, spec.for - tr.duration, spec.for, tr.ease);
    if (p >= 1) return;
    const away = 1 - p;
    switch (tr.kind) {
      case "fade":
        opacity *= p;
        break;
      case "slide": {
        const d = tr.direction ?? "left";
        // "left": comes in from the right moving left, leaves to the left.
        const axis = d === "left" || d === "right" ? "X" : "Y";
        const dirSign = d === "left" || d === "up" ? 1 : -1;
        const size = axis === "X" ? film.width : film.height;
        transforms.push(`translate${axis}(${(phase === "enter" ? 1 : -1) * dirSign * away * size}px)`);
        break;
      }
      case "wipe": {
        const d = tr.direction ?? "right";
        const hidden = `${(away * 100).toFixed(3)}%`;
        const sides = { right: [0, hidden, 0, 0], left: [0, 0, 0, hidden], down: [0, 0, hidden, 0], up: [hidden, 0, 0, 0] }[d];
        // Enter: reveal toward `d`; exit: hide in the same direction.
        const s = phase === "enter" ? sides : ({ right: [0, 0, 0, hidden], left: [0, hidden, 0, 0], down: [hidden, 0, 0, 0], up: [0, 0, hidden, 0] } as const)[d];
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

/** Create a film. */
export const film = (opts: FilmOptions) => new Film(opts);

/** A clip (typed helper; any object with `for` works). */
export const clip = <S>(spec: ClipSpec<S>) => spec;

/** Place clips one after another, each starting where the last ended minus `overlap` (for crossfades). */
export function series(specs: ClipSpec[], opts: { start?: number; overlap?: number } = {}) {
  let at = opts.start ?? 0;
  return specs.map((s, i) => {
    const placed = { ...s, at };
    at += s.for - (i < specs.length - 1 ? (opts.overlap ?? 0) : 0);
    return placed;
  });
}

/** Element helper: el("h1", { class: "title", style: { color: "#fff" } }, "Hello"). */
export function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, unknown> = {}, ...children: (Node | string)[]) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "style" && v && typeof v === "object") Object.assign(node.style, v);
    else if (k === "class") node.className = String(v);
    else node.setAttribute(k, String(v));
  }
  node.append(...children);
  return node;
}

/** Split text into one span per word (or letter), for staggered reveals. */
export function split(target: HTMLElement, text: string, by: "words" | "letters" = "words") {
  target.textContent = "";
  const parts = by === "words" ? text.split(/(\s+)/) : [...text];
  const spans: HTMLSpanElement[] = [];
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

/** The first `count` characters shown at `cps` characters per second, from time 0. */
export const typewriter = (text: string, t: number, cps = 24) => [...text].slice(0, Math.max(0, Math.floor(t * cps))).join("");

/** An image clip that fills the stage (`fit` like object-fit). Loaded before rendering starts. */
export function image(src: string, opts: Omit<ClipSpec, "setup"> & { fit?: "cover" | "contain"; draw?: ClipSpec<HTMLImageElement>["draw"] }) {
  return clip<HTMLImageElement>({
    ...opts,
    setup: async (root) => {
      const img = el("img", { src, style: { width: "100%", height: "100%", objectFit: opts.fit ?? "cover", display: "block" } });
      root.append(img);
      await img.decode().catch(() => console.error(`Reel: image ${src} didn't load`));
      return img;
    },
  });
}

/**
 * A video clip, frame-exact. Under the renderer each frame is decoded by ffmpeg and shown as an
 * image (browsers' <video> seeking isn't frame-exact); in the preview it's a <video>. Its sound is
 * added to the mix unless `muted`. `trim` skips the start of the file; `rate` changes speed.
 */
export function video(src: string, opts: Omit<ClipSpec, "setup" | "draw"> & { trim?: number; rate?: number; muted?: boolean; volume?: number; fit?: "cover" | "contain"; film?: Film }) {
  const rate = clamp(opts.rate ?? 1, 0.25, 4);
  if (!opts.muted && opts.film) opts.film.audio(src, { at: opts.at ?? 0, trim: opts.trim ?? 0, for: opts.for, volume: opts.volume ?? 1, rate: clamp(rate, 0.5, 2) });
  const style = { width: "100%", height: "100%", objectFit: opts.fit ?? "cover", display: "block" };
  const timeAt = (t: number) => (opts.trim ?? 0) + t * rate;
  if (window.__REEL_RENDER__) {
    const file = new URL(src, location.href).pathname;
    return clip<HTMLImageElement>({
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
      },
    });
  }
  return clip<HTMLVideoElement>({
    ...opts,
    setup: async (root) => {
      const v = el("video", { src, preload: "auto", playsinline: "", style });
      v.muted = true;
      root.append(v);
      await new Promise<void>((resolve) => {
        if (v.readyState >= 2) return resolve();
        v.addEventListener("loadeddata", () => resolve(), { once: true });
        v.addEventListener("error", () => (console.error(`Reel: video ${src} didn't load`), resolve()), { once: true });
      });
      return v;
    },
    draw: async (v, { t }) => {
      const target = timeAt(t);
      if (Math.abs(v.currentTime - target) < 1e-3) return;
      await new Promise<void>((resolve) => {
        v.addEventListener("seeked", () => resolve(), { once: true });
        v.currentTime = Math.min(target, Math.max(0, (v.duration || target) - 0.001));
        setTimeout(resolve, 1000);
      });
    },
  });
}

// ---------- Preview player ----------

function preview(f: Film, host: HTMLElement) {
  const bar = el("div", {
    class: "reel-preview",
    style: { position: "fixed", left: "0", right: "0", bottom: "0", display: "flex", gap: "10px", alignItems: "center", padding: "8px 12px", background: "rgba(10,10,10,0.92)", color: "#eee", font: "12px/1 ui-monospace, monospace", zIndex: "2147483647" },
  });
  const play = el("button", { style: { font: "inherit", padding: "4px 10px", cursor: "pointer" } }, "Play");
  const range = el("input", { type: "range", min: "0", max: String(f.frames), step: "1", value: "0", style: { flex: "1" } }) as HTMLInputElement;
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
  const show = async (n: number) => {
    frame = Math.max(0, Math.min(f.frames, n));
    range.value = String(frame);
    label.textContent = `${(frame / f.fps).toFixed(2)}s / ${f.duration.toFixed(2)}s · frame ${frame}`;
    await f.seek(frame / f.fps);
  };
  const syncSound = () => {
    const t = frame / f.fps;
    f.meta().audio.forEach((a, i) => {
      const s = sounds[i];
      const local = t - a.at;
      if (playing && local >= 0 && (a.for === undefined || local < a.for)) {
        s.currentTime = a.trim + local * a.rate;
        void s.play().catch(() => undefined);
      } else s.pause();
    });
  };
  const tick = async () => {
    if (!playing) return;
    const n = startFrame + Math.floor(((performance.now() - startedAt) / 1000) * f.fps);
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
    if (e.key === " ") (e.preventDefault(), toggle());
    if (e.key === "ArrowRight") void show(frame + (e.shiftKey ? f.fps : 1));
    if (e.key === "ArrowLeft") void show(frame - (e.shiftKey ? f.fps : 1));
  });
  void show(0);
}
