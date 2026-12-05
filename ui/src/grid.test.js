import assert from 'node:assert/strict';
import { layout, visibleRange, scrollToIndex, moveIndex, ratingForKey, buildCards, seriesCard, fitRect, zoomTransform, nextZoomTrack } from './grid.js';

const l = layout(1000, 170);
assert.equal(l.cols, 5);
assert.equal(l.cellW, 200);
assert.equal(l.rowH, 172);
assert.equal(layout(50).cols, 1);

// 100,000 photos = 20,000 rows, only a handful in the DOM
const v = visibleRange(0, 800, 172, 20000);
assert.equal(v.first, 0);
assert.ok(v.last - v.first < 12, 'too many rows in the DOM: ' + (v.last - v.first));
const mid = visibleRange(172 * 10000, 800, 172, 20000);
assert.ok(mid.first >= 9990 && mid.last <= 10010);
assert.deepEqual(visibleRange(0, 800, 172, 0), { first: 0, last: -1 });
assert.equal(visibleRange(1e9, 800, 172, 10).last, 9);

assert.equal(scrollToIndex(0, 5, 172, 0, 800), 0);
assert.equal(scrollToIndex(5 * 10, 5, 172, 0, 800), 10 * 172 + 172 - 800); // down
assert.equal(scrollToIndex(0, 5, 172, 5000, 800), 0); // up
assert.equal(scrollToIndex(5, 5, 172, 0, 800), 0); // already visible

assert.equal(moveIndex(0, 'ArrowLeft', 5, 100), 0);
assert.equal(moveIndex(0, 'ArrowDown', 5, 100), 5);
assert.equal(moveIndex(98, 'ArrowDown', 5, 100), 99);
assert.equal(moveIndex(7, 'ArrowUp', 5, 100), 2);
assert.equal(moveIndex(3, 'a', 5, 100), 3);
assert.equal(moveIndex(0, 'ArrowRight', 5, 0), 0);

assert.equal(ratingForKey('3'), 3);
assert.equal(ratingForKey('0'), 0);
assert.equal(ratingForKey('x'), -1);
assert.equal(ratingForKey('X'), -1);
assert.equal(ratingForKey('6'), null);
assert.equal(ratingForKey('a'), null);
const its = [
  { id: 1, series_id: null }, { id: 2, series_id: 7 }, { id: 3, series_id: 7 }, { id: 4, series_id: 7 },
  { id: 5, series_id: null }, { id: 6, series_id: 9 }, { id: 7, series_id: 9 }, { id: 8, series_id: 7 },
];
const { cards, cardOf } = buildCards(its, true);
assert.deepEqual(cards.map((c) => [c.start, c.n]), [[0, 1], [1, 3], [4, 1], [5, 2], [7, 1]]); // the second group of 7 is a separate card
assert.deepEqual(Array.from(cardOf), [0, 1, 1, 1, 2, 3, 3, 4]);
assert.equal(buildCards(its, false).cards.length, 8);
assert.equal(seriesCard(cards, 0, 1), 1);
assert.equal(seriesCard(cards, 1, 1), 3);
assert.equal(seriesCard(cards, 3, 1), -1);
assert.equal(seriesCard(cards, 3, -1), 1);
assert.equal(seriesCard(cards, 1, -1), -1);
assert.equal(buildCards([], true).cards.length, 0);
// fitRect: a 3:2 landscape photo in a 1000x800 box -> full width, centered vertically
const fr = fitRect(1000, 800, 3000, 2000);
assert.deepEqual([fr.left, Math.round(fr.top), fr.w, Math.round(fr.h)], [0, 67, 1000, 667]);
const fp = fitRect(1000, 800, 2000, 3000); // 2:3 portrait -> limited by height
assert.deepEqual([Math.round(fp.w), fp.h, Math.round(fp.left)], [533, 800, 233]);
assert.deepEqual(fitRect(0, 0, 3, 2), { left: 0, top: 0, w: 0, h: 0 });
// zoom: no box = unchanged; a face 10% wide grows but not above 8x; the face center lands at the box center
assert.deepEqual(zoomTransform(fr, 1000, 800, null), { s: 1, tx: 0, ty: 0 });
const z = zoomTransform(fr, 1000, 800, [0.4, 0.3, 0.1, 0.15]);
assert.ok(z.s > 3 && z.s <= 8, 'scale ' + z.s);
const cxs = fr.left + z.tx + z.s * (0.45 * fr.w), cys = fr.top + z.ty + z.s * (0.375 * fr.h);
assert.ok(Math.abs(cxs - 500) < 1e-6 && Math.abs(cys - 400) < 1e-6, 'face center is off the box center');
assert.equal(zoomTransform(fr, 1000, 800, [0.4, 0.3, 0.001, 0.001]).s, 8);
assert.equal(zoomTransform(fr, 1000, 800, [0, 0, 1, 1]).s, 1); // face larger than the box: we do not shrink
// face cycle: sorting by x, after the last one it returns to none
const fs = [{ track: 5, box: [0.6, 0, 0, 0] }, { track: 2, box: [0.1, 0, 0, 0] }];
assert.equal(nextZoomTrack(fs, null), 2);
assert.equal(nextZoomTrack(fs, 2), 5);
assert.equal(nextZoomTrack(fs, 5), null);
assert.equal(nextZoomTrack(fs, 99), null);
assert.equal(nextZoomTrack([], null), null);
console.log('grid.test.js: OK');
