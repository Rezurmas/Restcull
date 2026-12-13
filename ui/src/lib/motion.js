// Motion helpers. Every animation goes through `dur()`, so the system "reduce motion" setting turns
// movement off everywhere at once. Only transform and opacity are animated (compositor-only, no layout).
import { prefersReducedMotion } from 'svelte/motion';

// The same curves as the CSS tokens in theme.css (--ease-out, --ease-std, --ease-exit, --ease-spring), so a JS-driven
// motion (grow from the tile, glides, pops) feels like the CSS ones. A cubic Bezier through (0,0) and (1,1) with the
// control points (x1,y1) and (x2,y2), solved for x by Newton steps with a bisection fallback (as in CSS).
export function bezier(x1, y1, x2, y2) {
  const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx;
  const cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
  const X = (s) => ((ax * s + bx) * s + cx) * s;
  const Y = (s) => ((ay * s + by) * s + cy) * s;
  const dX = (s) => (3 * ax * s + 2 * bx) * s + cx;
  return (x) => {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    let s = x;
    for (let i = 0; i < 8; i++) {
      const err = X(s) - x;
      if (Math.abs(err) < 1e-6) return Y(s);
      const d = dX(s);
      if (Math.abs(d) < 1e-6) break;
      s -= err / d;
    }
    let lo = 0, hi = 1;
    s = x;
    for (let i = 0; i < 24; i++) {
      const v = X(s);
      if (Math.abs(v - x) < 1e-6) break;
      if (v < x) lo = s; else hi = s;
      s = (lo + hi) / 2;
    }
    return Y(s);
  };
}
export const easeOut = bezier(0, 0, 0.38, 0.9);
export const easeStd = bezier(0.2, 0, 0.38, 0.9);
export const easeExit = bezier(0.2, 0, 1, 0.9);
export const easeSpring = bezier(0.34, 1.4, 0.64, 1);

// Settings > View > Reduce motion does the same as the system setting (App sets it from the preference).
let userReduced = false;
export const setReducedMotion = (on) => { userReduced = !!on; };
export const reduced = () => userReduced || prefersReducedMotion.current;
export const dur = (ms) => (reduced() ? 0 : ms);
// Reduce, not remove: a plain fade is not a vestibular trigger (only scaling and panning large things is, WCAG 2.3.3 / MDN),
// so fades keep a short 100 ms and still tell the user that something changed. Everything that moves uses dur().
export const fdur = (ms) => (reduced() ? Math.min(ms, 100) : ms);

// Tier 0: what the user did with the keys is not animated (Emil Kowalski, NN/g: the more often an action is repeated, the
// less it should move). The last real input decides: a key press sets 'key', a pointer press sets 'pointer'. A transition
// asks `kdur()` when it STARTS (Svelte reads the parameters then), so the same panel moves when it is opened with the
// mouse and appears at once when it is opened with its shortcut.
let lastInput = 'pointer';
let lastPointerAt = 0; // when the mouse was last pressed: a count only nudges when the user's own click is what changed it
if (typeof window !== 'undefined') {
  window.addEventListener('keydown', () => { lastInput = 'key'; }, true);
  window.addEventListener('pointerdown', () => { lastInput = 'pointer'; lastPointerAt = performance.now(); }, true);
}
export const byKey = () => lastInput === 'key';
export const setLastInput = (v) => { lastInput = v; if (v === 'pointer') lastPointerAt = performance.now(); }; // for tests
export const kdur = (ms) => (byKey() ? 0 : dur(ms));
export const kfdur = (ms) => (byKey() ? 0 : fdur(ms));

// The DOMRect of a photo's tile in the grid, or null when the tile is not on screen (virtualised away or scrolled out).
export function tileRect(id) {
  const el = typeof document === 'undefined' ? null : document.querySelector(`figure[data-id="${id}"] .frame img`);
  const r = el?.getBoundingClientRect();
  return r && r.width > 0 && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth ? r : null;
}

// The loupe image grows out of the tile it was opened from (`from` = the tile's DOMRect, or a function giving it when the
// transition starts) and, played backwards, shrinks back into it. Falls back to a soft scale when the tile is not on screen.
export function growFrom(node, { from = null, duration = 260 } = {}) {
  if (typeof from === 'function') from = from();
  const to = node.getBoundingClientRect();
  if (!from || !to.width || !to.height) {
    return { duration: dur(byKey() ? 100 : 180), easing: easeOut, css: (t) => `opacity:${t};transform:scale(${0.96 + 0.04 * t})` };
  }
  const sx = from.width / to.width, sy = from.height / to.height;
  const dx = from.left + from.width / 2 - (to.left + to.width / 2);
  const dy = from.top + from.height / 2 - (to.top + to.height / 2);
  return {
    duration: dur(byKey() ? Math.min(duration, 130) : duration), // the tile keeps the eye oriented, but with the keys it is quick
    easing: easeStd,
    css: (t, u) => `transform-origin:center;transform:translate(${dx * u}px,${dy * u}px) scale(${sx + (1 - sx) * t},${sy + (1 - sy) * t});opacity:${Math.min(1, 0.35 + t)}`,
  };
}

// Moves a view smoothly: calls `set(t)` for t = 0..1 (eased) over `ms`. With reduced motion it jumps.
// Only one glide runs at a time, whichever component started it (the zoom view is shared by all panes), and any pointer
// input, a wheel turn or closing the view cancels it with `cancelGlide()`.
let stopGlide = () => {};
export function cancelGlide() {
  stopGlide();
  stopGlide = () => {};
}
export function glide(set, ms = 220) {
  cancelGlide();
  if (reduced() || typeof requestAnimationFrame === 'undefined') { set(1); return; }
  let raf = 0, stop = false;
  const t0 = performance.now();
  const step = (now) => {
    if (stop) return;
    const t = Math.min(1, (now - t0) / ms);
    set(easeOut(t));
    if (t < 1) raf = requestAnimationFrame(step);
  };
  raf = requestAnimationFrame(step);
  stopGlide = () => { stop = true; cancelAnimationFrame(raf); };
}

// Inertia: calls `step(dt)` every frame (dt in ms, at most 32) until it returns false. Shares the one-at-a-time rule of
// glide(): starting one stops the other, and cancelGlide() (any pointer input, a wheel turn, closing the view) stops it.
export function fling(step) {
  cancelGlide();
  if (reduced() || typeof requestAnimationFrame === 'undefined') return;
  let raf = 0, stop = false, last = performance.now();
  const tick = (now) => {
    if (stop) return;
    const dt = Math.max(0, Math.min(32, now - last)); // the frame time can be a hair before `last`
    last = now;
    if (step(dt) !== false) raf = requestAnimationFrame(tick);
  };
  raf = requestAnimationFrame(tick);
  stopGlide = () => { stop = true; cancelAnimationFrame(raf); };
}

// Dialog entrance: a small lift and scale, with the spring curve of the tokens.
export function pop(node, { duration = 180 } = {}) {
  return { duration: kdur(duration), easing: easeSpring, css: (t) => `opacity:${t};transform:translateY(${(1 - t) * 8}px) scale(${0.97 + 0.03 * t})` };
}

// A dialog leaving: quicker than it came and almost without travel, on the exit curve (Carbon: exits are faster).
export function popOut(node, { duration = 120 } = {}) {
  return { duration: kdur(duration), easing: easeExit, css: (t) => `opacity:${t};transform:translateY(${(1 - t) * 4}px) scale(${0.98 + 0.02 * t})` };
}

// A panel or a block that arrives from `x`/`y` px away (opacity + transform only, never width or height). Pointer only:
// with the keys it is instant. `out` is shorter and on the exit curve.
export function rise(node, { x = 0, y = -4, duration = 200 } = {}) {
  return { duration: kdur(duration), easing: easeOut, css: (t, u) => `opacity:${t};transform:translate(${x * u}px,${y * u}px)` };
}
export function riseOut(node, { x = 0, y = -4, duration = 120 } = {}) {
  return { duration: kdur(duration), easing: easeExit, css: (t, u) => `opacity:${t};transform:translate(${x * u}px,${y * u}px)` };
}
// A plain fade that is skipped for keys (fades survive reduced motion, see fdur).
export function kfade(node, { duration = 160, delay = 0 } = {}) {
  return { delay, duration: kfdur(duration), easing: easeStd, css: (t) => `opacity:${t}` };
}

// A number that changed (a count in the filter panel): a short nudge, so the eye finds what moved (use:bump={value}).
// Not on first render, not for the keys (marks made with the keyboard change many numbers a second), not when the number
// changed by itself (a scan or an analysis running in the background: only within 500 ms of the user's own click), not with reduced motion.
export function bump(node, value) {
  let last = value;
  return {
    update(next) {
      if (next === last) return;
      last = next;
      if (byKey() || performance.now() - lastPointerAt > 500 || reduced() || typeof node.animate !== 'function') return;
      node.animate([{ opacity: 0.35, transform: 'translateY(3px)' }, { opacity: 1, transform: 'none' }], { duration: 100, easing: 'cubic-bezier(0, 0, 0.38, 0.9)' });
    },
  };
}

// A mark that is taken away (a pick, a reject stroke) shrinks out; in a quick series it just disappears.
export function markOut(node, { duration = 100 } = {}) {
  return { duration: hurry ? 0 : dur(duration), easing: easeExit, css: (t) => `opacity:${t};transform:scale(${0.7 + 0.3 * t})` };
}

// A small mark (the selection tick) leaving: quicker than it came, on the exit curve.
export function shrinkOut(node, { duration = 90 } = {}) {
  return { duration: dur(duration), easing: easeExit, css: (t) => `opacity:${t};transform:scale(${0.6 + 0.4 * t})` };
}

// The pace guard of tier 0 (keyboard marks): while the user rates quickly, marks are applied without animation.
// `markPace(now)` returns true when the previous mark was less than `gap` ms ago (and records this one).
let lastMark = 0, hurry = false;
export function markPace(now = performance.now(), gap = 280, force = false) {
  const fast = force || now - lastMark < gap;
  lastMark = now;
  hurry = fast;
  return fast;
}
export const hurrying = () => hurry; // was the latest mark part of a quick series (or in Quick culling mode)?
