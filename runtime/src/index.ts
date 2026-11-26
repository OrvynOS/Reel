/**
 * Reel: make videos with code. Scenes are functions of time, rendered frame by frame in a
 * headless browser and encoded with ffmpeg. MIT licensed.
 *
 *   import { film, clip, tween, ease, fade } from "@orvyn/reel";
 */
export { clamp, ease, bezier, tween, progress, spring, springDuration, keys, stagger, mix, loop, pingpong, random, noise } from "./math";
export type { Easing, TweenOptions, SpringOptions } from "./math";
export { Film, film, clip, series, el, split, typewriter, image, video, fade, slide, wipe, zoom, blur } from "./reel";
export type { ClipSpec, ClipTime, Transition, AudioTrack, Cue, ReelMeta, FilmOptions } from "./reel";
