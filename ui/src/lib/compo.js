// Composition from the worker (worker/compo.py), turned into what the large view shows: the guide lines to draw,
// the rules the model sees in the frame, and a horizon tilt note. Pure, tested.

// model rule keys -> English names (translated in pl.js)
export const RULE_NAMES = {
  rule_of_thirds: 'rule of thirds', golden_ratio: 'golden ratio', center: 'centred', horizontal: 'horizontal lines',
  vertical: 'vertical lines', diagonal: 'diagonals', curved: 'curves', triangle: 'triangle', symmetric: 'symmetry',
  pattern: 'pattern', vanishing_point: 'vanishing point', fill_the_frame: 'fills the frame',
};
export const RULE_MIN = 0.5; // a rule counts as present from this probability
export const TILT_MIN = 1; // degrees: a horizon tilted less than this is level enough
export const TILT_MAX = 10; // the detector looks for lines within 10 degrees of level

const PHI = 0.381966;

/** The lines of a guide in image fractions: { v: [x...], h: [y...] }. */
export function guideLines(guide) {
  if (guide === 'phi') return { v: [PHI, 1 - PHI], h: [PHI, 1 - PHI] };
  if (guide === 'center') return { v: [0.5], h: [0.5] };
  return { v: [1 / 3, 2 / 3], h: [1 / 3, 2 / 3] };
}

/**
 * compo: the object from /api/faces (null when the photo was analysed without the composition models).
 * Returns null, or { score, rules: [{ key, name, p }] strongest first (only those >= RULE_MIN, at most `max`),
 * guide: 'thirds' | 'phi' | 'center', subject: [x, y] | null, horizon: [x0, y0, x1, y1] | null, tilt, tilted }.
 */
export function compoSummary(compo, max = 3) {
  if (!compo || typeof compo !== 'object' || !compo.rules) return null;
  const rules = Object.entries(compo.rules)
    .filter(([k, p]) => k in RULE_NAMES && typeof p === 'number' && p >= RULE_MIN)
    .sort((a, b) => b[1] - a[1])
    .slice(0, max)
    .map(([key, p]) => ({ key, name: RULE_NAMES[key], p }));
  const r = compo.rules;
  // the guide follows the placement rule the model is surest about; thirds when none stands out
  const place = [['thirds', r.rule_of_thirds ?? 0], ['phi', r.golden_ratio ?? 0], ['center', r.center ?? 0]];
  const top = place.reduce((a, b) => (b[1] > a[1] ? b : a));
  const guide = top[1] >= RULE_MIN ? top[0] : 'thirds';
  const horizon = Array.isArray(compo.horizon) && compo.horizon.length === 4 ? compo.horizon : null;
  const tilt = horizon && typeof compo.tilt === 'number' ? compo.tilt : 0;
  return {
    score: typeof compo.score === 'number' ? Math.min(5, Math.max(1, compo.score)) : null,
    rules,
    guide,
    subject: Array.isArray(compo.subject) && compo.subject.length === 2 ? compo.subject : null,
    horizon,
    tilt,
    tilted: !!horizon && Math.abs(tilt) >= TILT_MIN && Math.abs(tilt) <= TILT_MAX,
  };
}
