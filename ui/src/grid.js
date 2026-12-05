// Pure math of the virtualized grid (tested in grid.test.js).
export function layout(width, minCell = 170, aspect = 0.75, captionH = 22) {
  const cols = Math.max(1, Math.floor(width / minCell));
  const cellW = width / cols;
  return { cols, cellW, rowH: Math.round(cellW * aspect + captionH) };
}

export function visibleRange(scrollTop, viewH, rowH, rows, overscan = 2) {
  if (rows <= 0) return { first: 0, last: -1 };
  const first = Math.max(0, Math.floor(scrollTop / rowH) - overscan);
  const last = Math.min(rows - 1, Math.ceil((scrollTop + viewH) / rowH) + overscan);
  return { first, last };
}

// New scrollTop so that the row with index `index` is fully visible (unchanged if it already is).
export function scrollToIndex(index, cols, rowH, scrollTop, viewH) {
  const row = Math.floor(index / cols);
  const top = row * rowH;
  if (top < scrollTop) return top;
  if (top + rowH > scrollTop + viewH) return top + rowH - viewH;
  return scrollTop;
}

// Selection movement with arrow keys; returns the new index clamped to [0, n-1].
export function moveIndex(index, key, cols, n) {
  if (n <= 0) return 0;
  const d = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[key];
  if (d === undefined) return index;
  return Math.min(n - 1, Math.max(0, index + d));
}

export function ratingForKey(key) {
  if (key >= '1' && key <= '5') return Number(key);
  if (key === '0') return 0;
  if (key === 'x' || key === 'X') return -1;
  return null;
}

// Grid cards: consecutive photos with the same series_id form one card (a series); the rest are single cards.
// Returns { cards: [{start, n, key}], cardOf: Int32Array } (cardOf[i] = card index of photo i).
export function buildCards(items, grouped = true) {
  const cards = [];
  const cardOf = new Int32Array(items.length);
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    const last = cards[cards.length - 1];
    if (grouped && it.series_id != null && last && last.sid === it.series_id) {
      last.n++;
    } else {
      cards.push({ start: i, n: 1, sid: grouped ? it.series_id ?? null : null, key: it.series_id != null && grouped ? 's' + it.series_id : 'p' + it.id });
    }
    cardOf[i] = cards.length - 1;
  }
  return { cards, cardOf };
}

// Index of the first series card (n > 1) after `from` in direction `dir` (+1/-1); -1 when none.
export function seriesCard(cards, from, dir) {
  for (let i = from + dir; i >= 0 && i < cards.length; i += dir) if (cards[i].n > 1) return i;
  return -1;
}

export function hue(id) {
  return (id * 47) % 360;
}

// The rectangle an image with aspect aw:ah fits into within a W×H box (like object-fit: contain).
export function fitRect(W, H, aw, ah) {
  if (!aw || !ah || W <= 0 || H <= 0) return { left: 0, top: 0, w: Math.max(0, W), h: Math.max(0, H) };
  const k = Math.min(W / aw, H / ah);
  const w = aw * k, h = ah * k;
  return { left: (W - w) / 2, top: (H - h) / 2, w, h };
}

// Transform (translate + scale, origin 0 0) centering the face box box=[x,y,w,h] (fractions of the image)
// in a W×H box. The face fills about `fill` of the smaller box dimension; scale in [1, maxScale].
export function zoomTransform(fit, W, H, box, fill = 0.6, maxScale = 8) {
  if (!box) return { s: 1, tx: 0, ty: 0 };
  const fw = box[2] * fit.w, fh = box[3] * fit.h;
  const s = Math.max(1, Math.min(maxScale, (fill * Math.min(W, H)) / Math.max(fw, fh, 1)));
  const cx = (box[0] + box[2] / 2) * fit.w, cy = (box[1] + box[3] / 2) * fit.h;
  return { s, tx: W / 2 - fit.left - s * cx, ty: H / 2 - fit.top - s * cy };
}

// The next face to zoom to (cycle: none -> first -> second -> ... -> none). faces are sorted by x.
export function nextZoomTrack(faces, current) {
  const tracks = [...faces].sort((a, b) => a.box[0] - b.box[0]).map((f) => f.track);
  if (!tracks.length) return null;
  if (current == null) return tracks[0];
  const i = tracks.indexOf(current);
  return i < 0 || i === tracks.length - 1 ? null : tracks[i + 1];
}
