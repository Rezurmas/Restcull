// Multi-selection helpers (pure). The selection is a Set of photo ids; ranges follow the current view order.

export function rangeIds(list, anchorId, targetId) {
  const a = list.findIndex((x) => x.id === anchorId);
  const b = list.findIndex((x) => x.id === targetId);
  if (b < 0) return [];
  if (a < 0) return [targetId];
  const [lo, hi] = a < b ? [a, b] : [b, a];
  return list.slice(lo, hi + 1).map((x) => x.id);
}

export function toggleId(set, id) {
  const s = new Set(set);
  if (s.has(id)) s.delete(id);
  else s.add(id);
  return s;
}
