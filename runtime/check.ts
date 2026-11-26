/**
 * Reel runtime math, checked: tweens, every easing's ends, Bézier against CSS, exact springs
 * (settling, overshoot only when underdamped), keyframes, stagger, colour mixing, seeded randomness.
 * Rendering is tested in Rust (cargo test -p orvyn-reel).
 *
 *   pnpm --filter @orvyn/reel check
 */
import { bezier, ease, keys, mix, noise, random, spring, springDuration, stagger, tween } from "./src/math";

let failed = 0;
const ok = (name: string, pass: boolean, detail = "") => {
  if (!pass) failed++;
  console.log(`${pass ? "ok  " : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const near = (a: number, b: number, eps = 1e-6) => Math.abs(a - b) <= eps;

// ---------- Math ----------
ok("tween ends and middle", tween(-1, [0, 2], [10, 20]) === 10 && tween(1, [0, 2], [10, 20]) === 15 && tween(5, [0, 2], [10, 20]) === 20);
ok("tween unclamped extrapolates", tween(3, [0, 2], [0, 10], { clamp: false }) === 15);
const curves = Object.entries(ease).filter(([k, v]) => typeof v === "function" && !["step", "bezier"].includes(k)) as [string, (x: number) => number][];
ok(`all ${curves.length} easings start at 0 and end at 1`, curves.every(([, e]) => near(e(0), 0, 1e-9) && near(e(1), 1, 1e-9)), curves.filter(([, e]) => !(near(e(0), 0, 1e-9) && near(e(1), 1, 1e-9))).map(([k]) => k).join(","));
ok("cubic-bezier(.42,0,.58,1) is symmetric", near(bezier(0.42, 0, 0.58, 1)(0.5), 0.5, 1e-6));
ok("CSS ease at 0.5 ≈ 0.8024", near(ease.css(0.5), 0.8024, 2e-3), ease.css(0.5).toFixed(4));
ok("spring starts at from, ends at to", spring({ t: 0, from: 3, to: 7 }) === 3 && near(spring({ t: 10, from: 3, to: 7 }), 7, 1e-6));
const under = Array.from({ length: 300 }, (_, i) => spring({ t: i / 100, stiffness: 200, damping: 8 }));
ok("underdamped spring overshoots", Math.max(...under) > 1.2);
const critical = Array.from({ length: 300 }, (_, i) => spring({ t: i / 100, stiffness: 100, damping: 20 }));
ok("critically damped spring never overshoots", Math.max(...critical) <= 1 + 1e-9);
const over = Array.from({ length: 300 }, (_, i) => spring({ t: i / 100, stiffness: 100, damping: 60 }));
ok("overdamped spring never overshoots and rises", Math.max(...over) <= 1 + 1e-9 && over[100] > over[10]);
ok("spring is exact: any frame, any order", spring({ t: 0.7 }) === spring({ t: 0.7 }) && near(spring({ t: 0.35, velocity: 2 }), spring({ t: 0.35, velocity: 2 })));
const settle = springDuration({ stiffness: 170, damping: 26 });
ok("spring settles in a sensible time", settle > 0.3 && settle < 1.5, `${settle.toFixed(3)}s`);
ok("keyframes interpolate and hold", keys(-1, { 0: 5, 1: 15, 3: 0 }) === 5 && keys(0.5, { 0: 5, 1: 15, 3: 0 }) === 10 && keys(2, { 0: 5, 1: 15, 3: 0 }) === 7.5 && keys(9, { 0: 5, 1: 15, 3: 0 }) === 0);
ok("stagger from start, centre, end", stagger(2, 0.1) === 0.2 * 1 && near(stagger(0, 0.1, { count: 5, from: "center" }), 0.2) && near(stagger(0, 0.1, { count: 5, from: "end" }), 0.4));
ok("colour mix ends and middle", mix("#000", "#fff", 0) === "rgba(0, 0, 0, 1)" && mix("#000", "#fff", 1) === "rgba(255, 255, 255, 1)" && mix("#000000", "#ffffff", 0.5) === "rgba(186, 186, 186, 1)", mix("#000", "#fff", 0.5));
ok("seeded random repeats and spreads", random(42) === random(42) && random(42) !== random(43) && [...Array(1000)].every((_, i) => random(i) >= 0 && random(i) < 1));
ok("noise is smooth", Math.abs(noise(1.5) - noise(1.501)) < 0.01);

console.log(failed ? `\n${failed} failed` : "\nReel runtime: all checks passed");
process.exit(failed ? 1 : 0);
