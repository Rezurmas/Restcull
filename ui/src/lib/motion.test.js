import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { bezier, easeOut, easeStd, easeExit, easeSpring, markPace, hurrying, markOut, popOut, fling, dur, fdur, setReducedMotion, kdur, kfdur, byKey, setLastInput, rise, riseOut, bump } from './motion.js';

test('bezier: ends at 0 and 1, matches the CSS "ease" curve, is monotonic for the token curves', () => {
  for (const f of [easeOut, easeStd, easeExit, easeSpring]) {
    assert.equal(f(0), 0);
    assert.equal(f(1), 1);
  }
  // cubic-bezier(0.25, 0.1, 0.25, 1) is CSS "ease": 0.8024 at x = 0.5 (browser reference value)
  assert.ok(Math.abs(bezier(0.25, 0.1, 0.25, 1)(0.5) - 0.8024) < 0.002);
  for (const f of [easeOut, easeStd, easeExit]) {
    let prev = 0;
    for (let i = 1; i <= 100; i++) { const y = f(i / 100); assert.ok(y >= prev - 1e-9); prev = y; }
  }
  // the spring token overshoots 1 and settles back
  assert.ok(Math.max(...Array.from({ length: 99 }, (_, i) => easeSpring((i + 1) / 100))) > 1);
});

test('the JS curves are the CSS tokens (one source of truth)', () => {
  const css = readFileSync(new URL('./theme.css', import.meta.url), 'utf8');
  for (const [name, args] of [['ease-out', '0, 0, 0.38, 0.9'], ['ease-std', '0.2, 0, 0.38, 0.9'], ['ease-exit', '0.2, 0, 1, 0.9'], ['ease-spring', '0.34, 1.4, 0.64, 1']]) {
    assert.ok(css.includes(`--${name}: cubic-bezier(${args});`), name);
  }
});

test('reduced motion: movement is switched off, fades keep at most 100 ms', () => {
  setReducedMotion(true);
  assert.equal(dur(200), 0);
  assert.equal(fdur(200), 100);
  assert.equal(fdur(60), 60);
  setReducedMotion(false);
  assert.equal(dur(200), 200);
  assert.equal(fdur(200), 200);
});

test('markPace: a second mark within the gap counts as a quick series', () => {
  markPace(10_000);
  assert.equal(markPace(10_100), true);
  assert.equal(markPace(10_500), false);
  assert.equal(markPace(10_800, 280), false);
  assert.equal(markPace(10_900, 280), true);
});

test('hurrying: a mark in a quick series (or in Quick culling mode) leaves without animation', () => {
  markPace(20_000);
  markPace(20_100);
  assert.equal(hurrying(), true);
  assert.equal(markOut({}).duration, 0);
  markPace(21_000);
  assert.equal(hurrying(), false);
  assert.equal(markOut({}).duration, 100);
  markPace(22_000, 280, true); // Quick culling: forced
  assert.equal(hurrying(), true);
  assert.ok(popOut({}).duration < 180); // a dialog leaves faster than it comes (pop: 180)
});

test('fling does nothing without requestAnimationFrame or under Reduce motion', () => {
  let called = 0;
  fling(() => { called++; });
  setReducedMotion(true);
  fling(() => { called++; });
  setReducedMotion(false);
  assert.equal(called, 0);
});

test('Reduce motion keeps colour and opacity changes, drops movement (theme.css)', () => {
  const css = readFileSync(new URL('./theme.css', import.meta.url), 'utf8');
  const rules = css.match(/transition-property: opacity, color, background-color[^;]*!important/g) ?? [];
  assert.equal(rules.length, 2); // the media query and the .reduce-motion class
  for (const r of rules) assert.ok(!/transform/.test(r));
});

test('tile marks use tokens, not literal milliseconds (docs/MIKROANIMACJE-PLAN.md, A3)', () => {
  for (const f of ['../components/Grid.svelte', '../components/Icon.svelte']) {
    const src = readFileSync(new URL(f, import.meta.url), 'utf8');
    const style = src.slice(src.indexOf('<style>'));
    assert.deepEqual(style.match(/\b\d+(\.\d+)?m?s\b/g)?.filter((x) => x !== '0s') ?? [], [], f);
  }
});

test('tier 0: after a key press panels and fades are instant, after a pointer press they move', () => {
  setReducedMotion(false);
  setLastInput('pointer');
  assert.equal(kdur(200), 200);
  assert.equal(kfdur(140), 140);
  assert.equal(rise(null, { duration: 200 }).duration, 200);
  setLastInput('key');
  assert.equal(byKey(), true);
  assert.equal(kdur(200), 0);
  assert.equal(kfdur(140), 0);
  assert.equal(rise(null, { duration: 200 }).duration, 0);
  assert.equal(riseOut(null).duration, 0);
  setLastInput('pointer');
  setReducedMotion(true);
  assert.equal(kdur(200), 0, 'reduced motion still wins');
  assert.equal(kfdur(300), 100, 'a fade keeps 100 ms');
  setReducedMotion(false);
});

test('rise moves only opacity and transform (never width or height)', () => {
  setLastInput('pointer');
  const css = rise(null, { x: -8, y: 0, duration: 200 }).css(0.5, 0.5);
  assert.match(css, /^opacity:[\d.]+;transform:translate\(/);
  assert.ok(!/width|height|margin|top|left/.test(css));
});

test('bump: nudges only a changed value, not for the keys, not on the same value', async () => {
  const calls = [];
  const node = { animate: (...a) => calls.push(a) };
  setReducedMotion(false);
  setLastInput('pointer');
  const b = bump(node, 3);
  b.update(3);
  assert.equal(calls.length, 0, 'same value');
  b.update(4);
  assert.equal(calls.length, 1);
  setLastInput('key');
  b.update(5);
  assert.equal(calls.length, 1, 'with the keys it stays still');
  setLastInput('pointer');
  await new Promise((r) => setTimeout(r, 520));
  b.update(6);
  assert.equal(calls.length, 1, 'a number that changes by itself (background scan) stays still');
  setLastInput('pointer');
  b.update(7);
  assert.equal(calls.length, 2, 'right after a click it nudges');
});

test('no component animates width or height any more (layout), except the documented ones', () => {
  const dir = new URL('../components/', import.meta.url);
  for (const f of ['Sidebar.svelte', 'QuickBar.svelte', 'Tabs.svelte']) {
    const src = readFileSync(new URL(f, dir), 'utf8');
    assert.ok(!/transition[^;{]*\b(width|height)\b/.test(src), f + ' transitions width/height');
    assert.ok(!/transition:slide/.test(src), f + ' uses slide');
  }
});
