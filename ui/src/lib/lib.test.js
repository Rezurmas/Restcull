import { test } from 'node:test';
import assert from 'node:assert/strict';
import { defaultFilter, isActive, matches, sortItems, applyView, counts, groupSeries } from './filter.js';
import { createHistory, record, takeUndo, takeRedo, undoChanges, redoChanges } from './history.js';
import { actionForKey } from './keys.js';
import { classify, plan, chooseInSeries } from './suggest.js';
import { rangeIds, toggleId } from './selection.js';
import { reasons, exposureText, softText, isMotion, LEVELS } from './flags.js';

const P = (id, o = {}) => ({ id, name: `IMG_${id}.JPG`, order_key: id, rating: null, pick: false, label: null, flag_eyes: 0, flag_blur: 0, suggested: false, raw: 0, score: null, exif_ts: null, series_id: null, series_count: null, ...o });

test('filters', () => {
  const items = [P(1), P(2, { rating: 3 }), P(3, { rating: -1 }), P(4, { pick: true, label: 'Red' }), P(5, { rating: 5, flag_eyes: 2, raw: 2 })];
  const ids = (f) => items.filter((it) => matches(it, { ...defaultFilter(), ...f })).map((x) => x.id);
  assert.deepEqual(ids({}), [1, 2, 3, 4, 5]);
  assert.deepEqual(ids({ status: 'unrated' }), [1]); // a picked photo counts as decided
  assert.deepEqual(ids({ status: 'rated', minRating: 4 }), [5]);
  assert.deepEqual(ids({ status: 'picked' }), [4]);
  assert.deepEqual(ids({ status: 'rejected', hideRejected: true }), [3]); // hide does not fight the explicit status
  assert.deepEqual(ids({ hideRejected: true }), [1, 2, 4, 5]);
  assert.deepEqual(ids({ labels: ['Red', 'Blue'] }), [4]);
  assert.deepEqual(ids({ eyes: true, raw: true }), [5]);
  assert.deepEqual(ids({ q: 'img_2' }), [2]);
  assert.equal(isActive(defaultFilter()), false);
  assert.equal(isActive({ ...defaultFilter(), blur: true }), true);
  const c = counts(items);
  assert.deepEqual([c.all, c.unrated, c.rated, c.rejected, c.picked, c.labels.Red, c.eyes, c.raw], [5, 1, 2, 1, 1, 1, 1, 1]);
});

test('sorting keeps missing values last and is stable by file order', () => {
  const items = [P(1, { exif_ts: 30, score: 0.2 }), P(2, { exif_ts: null, score: 0.9 }), P(3, { exif_ts: 10, score: null }), P(4, { rating: -1 }), P(5, { rating: 4 }), P(6, { pick: true })];
  assert.deepEqual(sortItems(items, 'time').map((x) => x.id), [3, 1, 2, 4, 5, 6]);
  assert.deepEqual(sortItems(items, 'score').map((x) => x.id), [2, 1, 3, 4, 5, 6]);
  assert.deepEqual(sortItems(items, 'rating').map((x) => x.id), [5, 6, 1, 2, 3, 4]);
  const named = [P(1, { name: 'IMG_10.JPG' }), P(2, { name: 'img_9.jpg' })];
  assert.deepEqual(sortItems(named, 'name').map((x) => x.id), [2, 1]); // numeric, case-insensitive
  assert.deepEqual(items.map((x) => x.id), [1, 2, 3, 4, 5, 6]); // input untouched
  assert.deepEqual(applyView(items, { ...defaultFilter(), hideRejected: true }, 'order').map((x) => x.id), [1, 2, 3, 5, 6]);
});

test('history: undo/redo replays full states and drops no-op batches', () => {
  const h = createHistory(2);
  const s = (rating, label = null, pick = false) => ({ rating, label, pick });
  assert.equal(record(h, 'noop', [{ id: 1, before: s(3), after: s(3) }]), false);
  record(h, 'a', [{ id: 1, before: s(null), after: s(5, 'Red') }]);
  record(h, 'b', [{ id: 2, before: s(-1), after: s(null, null, true) }]);
  const e = takeUndo(h);
  assert.equal(e.label, 'b');
  assert.deepEqual(undoChanges(e), [{ id: 2, rating: -1, label: '', pick: false }]);
  assert.deepEqual(redoChanges(takeRedo(h)), [{ id: 2, rating: 0, label: '', pick: true }]);
  record(h, 'c', [{ id: 3, before: s(null), after: s(1) }]); // limit 2: 'a' falls off
  assert.deepEqual(h.past.map((x) => x.label), ['b', 'c']);
  takeUndo(h);
  record(h, 'd', [{ id: 4, before: s(null), after: s(2) }]); // a new action clears redo
  assert.equal(takeRedo(h), null);
});

test('keys', () => {
  const k = (key, o = {}) => actionForKey({ key, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...o });
  assert.deepEqual(k('3'), { type: 'rate', value: 3 });
  assert.deepEqual(k('x'), { type: 'rate', value: -1 });
  assert.deepEqual(k('X'), { type: 'rate', value: -1 });
  assert.deepEqual(k('7'), { type: 'label', value: 'Yellow' });
  assert.deepEqual(k('p'), { type: 'pick' });
  assert.deepEqual(k('n'), { type: 'series', dir: 1 });
  assert.deepEqual(k('N', { shiftKey: true }), { type: 'series', dir: -1 });
  assert.deepEqual(k('z', { ctrlKey: true }), { type: 'undo' });
  assert.deepEqual(k('Z', { ctrlKey: true, shiftKey: true }), { type: 'redo' });
  assert.deepEqual(k('y', { ctrlKey: true }), { type: 'redo' });
  assert.equal(k('c', { ctrlKey: true }), null); // copy stays with the browser
  assert.equal(k('3', { altKey: true }), null);
  assert.deepEqual(k('ArrowLeft', { shiftKey: true }), { type: 'move', key: 'ArrowLeft', extend: true });
  assert.equal(k('q'), null);
  assert.deepEqual(k('b', { ctrlKey: true }), { type: 'sidebar' });
  assert.deepEqual(k(',', { ctrlKey: true }), { type: 'settings' });
  assert.deepEqual(k('-'), { type: 'thumb', dir: -1 });
  assert.deepEqual(k('='), { type: 'thumb', dir: 1 });
  assert.deepEqual(k('+', { shiftKey: true }), { type: 'thumb', dir: 1 });
  assert.deepEqual(k('b'), { type: 'boxes' }); // without Ctrl, B still toggles the face boxes
});

test('suggestions never touch the user decisions', () => {
  const s = { series_id: 7, series_count: 3 };
  const items = [
    P(1, { ...s, suggested: true }),
    P(2, { ...s, flag_eyes: 2 }),
    P(3, { ...s, flag_blur: 1, rating: 4 }), // rated by the user
    P(4, { flag_eyes: 2 }), // single photo
    P(5, { ...s, suggested: true, flag_blur: 1, series_id: 8 }),
    P(6, { flag_eyes: 1 }),
    P(7),
  ];
  assert.equal(classify(items[2]), null);
  const r = plan(items);
  assert.deepEqual(r.groups.pick.map((x) => x.id), [1]);
  assert.deepEqual(r.groups.reject.map((x) => x.id), [2]);
  assert.deepEqual(r.groups.review.map((x) => x.id), [4, 5, 6]);
  assert.deepEqual(r.changes, [{ id: 1, pick: true }, { id: 2, rating: -1 }]);
  assert.deepEqual(plan(items, { pick: false, reject: true }).changes, [{ id: 2, rating: -1 }]);
  assert.deepEqual(chooseInSeries(items, items[1]), [{ id: 2, pick: true }, { id: 1, rating: -1 }]);
  assert.deepEqual(chooseInSeries(items, items[6]), []);
});

test('selection', () => {
  const list = [P(1), P(2), P(3), P(4)];
  assert.deepEqual(rangeIds(list, 3, 1), [1, 2, 3]);
  assert.deepEqual(rangeIds(list, 2, 2), [2]);
  assert.deepEqual(rangeIds(list, 9, 2), [2]); // anchor gone (filtered out): just the target
  const s = toggleId(new Set([1]), 2);
  assert.deepEqual([...s], [1, 2]);
  assert.deepEqual([...toggleId(s, 1)], [2]);
});

test('exposure and softness: filters, counts and suggestions', () => {
  const items = [
    P(1),
    P(2, { flag_exp: 1, clip_hi: 0.12, ev: 2.6 }),
    P(3, { flag_exp: 2, ev: -3.1 }),
    P(4, { flag_soft: 1, aniso: 0.2, series_id: 5, series_count: 3 }),
    P(5, { flag_soft: 1, aniso: 0.9 }),
  ];
  const ids = (f) => items.filter((it) => matches(it, { ...defaultFilter(), ...f })).map((x) => x.id);
  assert.deepEqual(ids({ exposure: true }), [2, 3]);
  assert.deepEqual(ids({ soft: true }), [4, 5]);
  assert.ok(isActive({ ...defaultFilter(), soft: true }) && isActive({ ...defaultFilter(), exposure: true }));
  const c = counts(items);
  assert.equal(c.exposure, 2);
  assert.equal(c.soft, 2);
  // a soft frame inside a series is a reject candidate, on its own only something to look at; exposure is only ever "review"
  assert.deepEqual(classify(items[3]), { bucket: 'reject', reason: 'Motion blur' });
  assert.deepEqual(classify(items[4]), null);
  assert.deepEqual(classify(items[1]), { bucket: 'review', reason: 'Overexposed' });
  assert.deepEqual(classify(items[2]), { bucket: 'review', reason: 'Underexposed' });
  // the suggested frame with a flag goes to review, never to pick; a rated one is never touched
  assert.equal(classify(P(6, { suggested: true, flag_soft: 1 })).bucket, 'review');
  assert.equal(classify(P(7, { flag_exp: 1, rating: 2 })), null);
  assert.equal(classify(P(8, { flag_soft: 1, series_count: 4, pick: true })), null);
});

test('reasons explain the flags in words', () => {
  assert.deepEqual(reasons(P(1)), []);
  assert.match(exposureText(P(1, { flag_exp: 1, clip_hi: 0.12 })), /12% of the frame is blown out/);
  assert.match(exposureText(P(1, { flag_exp: 1, clip_hi: 0.002, ev: 2.4 })), /very bright \(\+2\.4 EV\)/);
  assert.match(exposureText(P(1, { flag_exp: 2, ev: -3 })), /3 EV below middle grey/);
  assert.equal(exposureText(P(1)), '');
  assert.ok(isMotion(P(1, { flag_soft: 1, aniso: 0.3 })) && !isMotion(P(1, { flag_soft: 1, aniso: 0.8 })) && !isMotion(P(1, { aniso: 0.1 })));
  assert.match(softText(P(1, { flag_soft: 1, aniso: 0.3 })), /^Motion blur/);
  assert.match(softText(P(1, { flag_soft: 1, aniso: 0.8 })), /^Soft/);
  const r = reasons(P(1, { flag_eyes: 2, flag_blur: 1, flag_soft: 1, aniso: 0.2, flag_exp: 2, ev: -3 }));
  assert.deepEqual(r.map((x) => x.key), ['eyes', 'blur', 'soft', 'exp']);
  assert.equal(r[0].tone, 'bad');
  assert.deepEqual(LEVELS.map((l) => l.key), ['gentle', 'balanced', 'strict']);
});

test('series stay together in every sort order', () => {
  const S = (id, sid, rating) => ({ id, name: 'p' + id, order_key: id, series_id: sid, rating });
  const items = [S(1, 7, 2), S(2, 7, 5), S(3, null, 4), S(4, 9, 3), S(5, 7, null), S(6, 9, 1)];
  // by rating: 2 (series 7) brings 1 and 5 with it; 3 single; 4 (series 9) brings 6
  assert.deepEqual(applyView(items, defaultFilter(), 'rating', true).map((x) => x.id), [2, 1, 5, 3, 4, 6]);
  // without grouping the plain sort order stays
  assert.deepEqual(applyView(items, defaultFilter(), 'rating', false).map((x) => x.id), [2, 3, 4, 1, 6, 5]);
  // file order is already grouped
  assert.deepEqual(applyView(items, defaultFilter(), 'order', true).map((x) => x.id), [1, 2, 3, 4, 5, 6]);
  assert.deepEqual(groupSeries([]), []);
});

import { compoSummary, guideLines, RULE_NAMES } from './compo.js';

test('composition summary', () => {
  assert.equal(compoSummary(null), null);
  assert.equal(compoSummary({}), null);
  const rules = Object.fromEntries(Object.keys(RULE_NAMES).map((k) => [k, 0.01]));
  const c = compoSummary({ rules: { ...rules, rule_of_thirds: 0.91, symmetric: 0.62, pattern: 0.55, horizontal: 0.7 }, score: 3.42, subject: [0.33, 0.4], horizon: [0, 0.6, 1, 0.64], tilt: 2.3, m5: 0.31 });
  assert.deepEqual(c.rules.map((r) => r.key), ['rule_of_thirds', 'horizontal', 'symmetric']); // strongest first, at most 3
  assert.equal(c.guide, 'thirds');
  assert.equal(c.tilted, true);
  assert.equal(c.score, 3.42);
  // golden ratio wins the guide when the model is surer about it
  assert.equal(compoSummary({ rules: { ...rules, rule_of_thirds: 0.6, golden_ratio: 0.8 } }).guide, 'phi');
  assert.equal(compoSummary({ rules: { ...rules, center: 0.97 } }).guide, 'center');
  // nothing stands out: thirds, no rules listed, no horizon
  const none = compoSummary({ rules, score: 0.2, horizon: null });
  assert.deepEqual([none.guide, none.rules.length, none.tilted, none.score], ['thirds', 0, false, 1]);
  // a nearly level horizon is not a tilt note
  assert.equal(compoSummary({ rules, horizon: [0, 0.5, 1, 0.5], tilt: 0.4 }).tilted, false);
  assert.deepEqual(guideLines('center'), { v: [0.5], h: [0.5] });
  assert.equal(guideLines('thirds').v.length, 2);
});

test('composition key', () => {
  assert.deepEqual(actionForKey({ key: 'k' }), { type: 'compo' });
});

test('face blur model: flag text says the kind, check note is a warning, single blurry photo goes to review', () => {
  const r = (o) => reasons(P(1, o));
  assert.deepEqual(r({ flag_blur: 1, blur_model: 1, blur_note: 3, blur_type: 1 }).map((x) => x.text), ['Blurry face: missed focus']);
  assert.deepEqual(r({ flag_blur: 1, blur_model: 1, blur_note: 3, blur_type: 2 }).map((x) => x.text), ['Blurry face: motion']);
  assert.deepEqual(r({ flag_blur: 1, blur_model: 0 }).map((x) => x.text), ['Blurry face']); // series comparison only
  assert.deepEqual(r({ blur_note: 2, blur_type: 1 }).map((x) => [x.key, x.tone]), [['focus', 'warn']]);
  assert.deepEqual(r({ blur_note: 1, blur_type: 1 }), []); // out of the focal plane: information on the face box only
  assert.deepEqual(classify(P(1, { flag_blur: 1, blur_model: 1 })), { bucket: 'review', reason: 'Blurry face (single photo)' });
  assert.equal(classify(P(1, { blur_note: 2 })), null);
});
