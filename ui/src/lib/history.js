// Undo / redo of mark changes. An entry is what the server returned for one batch:
// { label, deltas: [{ id, before: {rating, label, pick}, after: {...} }] }.
// Undo sends the "before" states back, redo the "after" states; both are full states, so the
// server's rules between rating, pick and label cannot alter them.

export function createHistory(limit = 300) {
  return { past: [], future: [], limit };
}

const same = (a, b) => a.rating === b.rating && a.label === b.label && a.pick === b.pick;

export function record(h, label, deltas) {
  const changed = deltas.filter((d) => !same(d.before, d.after));
  if (!changed.length) return false;
  h.past.push({ label, deltas: changed });
  if (h.past.length > h.limit) h.past.shift();
  h.future.length = 0;
  return true;
}

export function takeUndo(h) {
  const e = h.past.pop();
  if (e) h.future.push(e);
  return e ?? null;
}

export function takeRedo(h) {
  const e = h.future.pop();
  if (e) h.past.push(e);
  return e ?? null;
}

const toChange = (id, s) => ({ id, rating: s.rating ?? 0, label: s.label ?? '', pick: !!s.pick });

export function undoChanges(entry) {
  return entry.deltas.map((d) => toChange(d.id, d.before));
}

export function redoChanges(entry) {
  return entry.deltas.map((d) => toChange(d.id, d.after));
}
