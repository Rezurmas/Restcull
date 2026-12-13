// Filters and sorting of the photo list (pure functions, tested in lib.test.js).
// The UI keeps the whole folder in memory, so filtering 20,000 photos is a plain array pass.

export const LABELS = ['Red', 'Yellow', 'Green', 'Blue', 'Purple'];
export const LABEL_COLORS = { Red: '#f0524f', Yellow: '#e8c547', Green: '#4fbf6a', Blue: '#4c8dff', Purple: '#a46ee8' };

export const SORTS = [
  { key: 'order', name: 'File order' },
  { key: 'time', name: 'Capture time' },
  { key: 'score', name: 'Suggestion score' },
  { key: 'rating', name: 'Rating' },
  { key: 'name', name: 'File name' },
];

// status: 'all' | 'unrated' | 'rated' | 'picked' | 'rejected'
export function defaultFilter() {
  return { status: 'all', minRating: 1, labels: [], eyes: false, blur: false, soft: false, exposure: false, suggested: false, raw: false, hideRejected: false, q: '' };
}

export function isActive(f) {
  const d = defaultFilter();
  return f.status !== d.status || f.labels.length > 0 || f.eyes || f.blur || f.soft || f.exposure || f.suggested || f.raw || f.hideRejected || f.q.trim() !== '';
}

export function matches(it, f) {
  const r = it.rating;
  switch (f.status) {
    case 'unrated': if (r != null || it.pick) return false; break;
    case 'rated': if (r == null || r < Math.max(1, f.minRating)) return false; break;
    case 'picked': if (!it.pick) return false; break;
    case 'rejected': if (r !== -1) return false; break;
  }
  if (f.hideRejected && r === -1 && f.status !== 'rejected') return false;
  if (f.labels.length && !f.labels.includes(it.label)) return false;
  if (f.eyes && !(it.flag_eyes === 1 || it.flag_eyes === 2)) return false;
  if (f.blur && !it.flag_blur) return false;
  if (f.soft && !it.flag_soft) return false;
  if (f.exposure && !it.flag_exp) return false;
  if (f.suggested && !it.suggested) return false;
  if (f.raw && !it.raw) return false;
  const q = f.q.trim().toLowerCase();
  if (q && !it.name.toLowerCase().includes(q)) return false;
  return true;
}

const byOrder = (a, b) => a.order_key - b.order_key || a.id - b.id;
// missing values always go to the end, whatever the direction
const nullsLast = (x, y, cmp) => (x == null ? (y == null ? 0 : 1) : y == null ? -1 : cmp(x, y));
const ratingRank = (r) => (r == null ? 0 : r === -1 ? -1 : r);
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

export function sortItems(items, key) {
  const a = items.slice();
  switch (key) {
    case 'time': return a.sort((x, y) => nullsLast(x.exif_ts, y.exif_ts, (p, q) => p - q) || byOrder(x, y));
    case 'score': return a.sort((x, y) => nullsLast(x.score, y.score, (p, q) => q - p) || byOrder(x, y));
    case 'rating': return a.sort((x, y) => ratingRank(y.rating) - ratingRank(x.rating) || (y.pick - x.pick) || byOrder(x, y));
    case 'name': return a.sort((x, y) => collator.compare(x.name, y.name) || x.id - y.id);
    default: return a.sort(byOrder);
  }
}

// grouped: the frames of a burst series stay together in every sort order (a series sits where its first frame in that
// order is, its frames keep that order among themselves), so a series is one card whatever the sorting.
export function applyView(items, f, sortKey, grouped = false) {
  const sorted = sortKey === 'order' ? items : sortItems(items, sortKey); // items arrive in file order
  const shown = sorted.filter((it) => matches(it, f));
  return grouped && sortKey !== 'order' ? groupSeries(shown) : shown;
}

export function groupSeries(list) {
  const bySeries = new Map();
  for (const it of list) {
    if (it.series_id == null) continue;
    const g = bySeries.get(it.series_id);
    if (g) g.push(it); else bySeries.set(it.series_id, [it]);
  }
  const out = [];
  for (const it of list) {
    if (it.series_id == null) { out.push(it); continue; }
    const g = bySeries.get(it.series_id);
    if (g) { out.push(...g); bySeries.delete(it.series_id); } // the first frame met brings its whole series
  }
  return out;
}

export function counts(items) {
  const c = { all: items.length, unrated: 0, rated: 0, picked: 0, rejected: 0, eyes: 0, blur: 0, soft: 0, exposure: 0, suggested: 0, raw: 0, labels: {} };
  for (const l of LABELS) c.labels[l] = 0;
  for (const it of items) {
    if (it.rating == null && !it.pick) c.unrated++;
    if (it.rating >= 1) c.rated++;
    if (it.rating === -1) c.rejected++;
    if (it.pick) c.picked++;
    if (it.flag_eyes === 1 || it.flag_eyes === 2) c.eyes++;
    if (it.flag_blur) c.blur++;
    if (it.flag_soft) c.soft++;
    if (it.flag_exp) c.exposure++;
    if (it.suggested) c.suggested++;
    if (it.raw) c.raw++;
    if (it.label in c.labels) c.labels[it.label]++;
  }
  return c;
}
