// Keyboard map (pure, tested). Returns an action object or null; the caller decides what applies
// in the current mode (grid, loupe, dialog).
const LABEL_KEYS = { 6: 'Red', 7: 'Yellow', 8: 'Green', 9: 'Blue' };

export function actionForKey(e) {
  const k = e.key;
  const mod = e.ctrlKey || e.metaKey;
  if (mod && !e.altKey) {
    const l = k.toLowerCase();
    if (l === 'z') return { type: e.shiftKey ? 'redo' : 'undo' };
    if (l === 'y') return { type: 'redo' };
    if (l === 'a') return { type: 'selectAll' };
    if (l === 'b') return { type: 'sidebar' };
    if (k === ',') return { type: 'settings' };
    return null; // leave browser shortcuts alone
  }
  if (e.altKey) return null;
  if (k >= '1' && k <= '5') return { type: 'rate', value: Number(k) };
  if (k === '0') return { type: 'rate', value: 0 };
  if (k in LABEL_KEYS) return { type: 'label', value: LABEL_KEYS[k] };
  if (e.shiftKey && k.toLowerCase() === 'n') return { type: 'series', dir: -1 }; // Shift+N: previous series (P is pick, as in Lightroom)
  switch (k.toLowerCase()) {
    case 'x': return { type: 'rate', value: -1 };
    case 'p': return { type: 'pick' };
    case 'u': return { type: 'unflag' };
    case 's': return { type: 'chooseInSeries' };
    case 'g': return { type: 'toggleGroup' };
    case 'n': return { type: 'series', dir: 1 };
    case 'c': return { type: 'compare' };
    case 'f': return { type: 'faceZoom' };
    case 'b': return { type: 'boxes' };
    case 'k': return { type: 'compo' };
    case 'z': return { type: 'zoom100' };
    case 'i': return { type: 'inspector' };
    case '?': return { type: 'help' };
    case '-': return { type: 'thumb', dir: -1 };
    case '=': case '+': return { type: 'thumb', dir: 1 };
  }
  if (k === 'Enter' || k === ' ') return { type: 'loupe' };
  if (k === 'Escape') return { type: 'escape' };
  if (k.startsWith('Arrow')) return { type: 'move', key: k, extend: e.shiftKey };
  if (k === 'Home' || k === 'End') return { type: 'jump', end: k === 'End', extend: e.shiftKey };
  return null;
}
