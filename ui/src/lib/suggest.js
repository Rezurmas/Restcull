// "Apply suggestions": sorts the photos the user has not decided on yet into three groups, each with
// a reason, and builds the batch of changes for the groups the user chooses. The user's own marks always
// win: a photo with a rating (stars or reject) or a pick is never touched.
//
//   pick   = the suggested frame of a burst series with no red flag
//   reject = a frame of a series that is not the suggested one and has closed eyes, a blurry face or is much softer than its neighbours
//   review = a flag the program is not sure enough about: possibly closed eyes, a flagged suggested frame,
//            closed eyes on a single photo (often on purpose: a laugh, a pose), an exposure flag (a dark or bright
//            mood is often intended), a soft frame on its own, a blurry face on a single photo (face blur model)

import { isMotion } from './flags.js';

export const BUCKETS = ['pick', 'review', 'reject'];

export function classify(it) {
  if (it.rating != null || it.pick) return null; // decided by the user
  const inSeries = (it.series_count ?? 0) > 1;
  const closed = it.flag_eyes === 2, maybe = it.flag_eyes === 1, blur = !!it.flag_blur, soft = !!it.flag_soft, exp = !!it.flag_exp;
  if (it.suggested) {
    if (closed || blur || soft || exp) return { bucket: 'review', reason: 'Suggested, but flagged' };
    return { bucket: 'pick', reason: 'Best frame of the series' };
  }
  if (inSeries && closed) return { bucket: 'reject', reason: 'Eyes closed' };
  if (inSeries && blur) return { bucket: 'reject', reason: 'Blurry face' };
  if (inSeries && soft) return { bucket: 'reject', reason: isMotion(it) ? 'Motion blur' : 'Soft frame' };
  if (closed) return { bucket: 'review', reason: 'Eyes closed (single photo)' };
  if (blur) return { bucket: 'review', reason: 'Blurry face (single photo)' };
  if (maybe) return { bucket: 'review', reason: 'Eyes possibly closed' };
  if (exp) return { bucket: 'review', reason: it.flag_exp === 1 ? 'Overexposed' : 'Underexposed' };
  return null;
}

export function plan(items, apply = { pick: true, reject: true }) {
  const groups = { pick: [], review: [], reject: [] };
  const reasons = {};
  for (const it of items) {
    const c = classify(it);
    if (!c) continue;
    groups[c.bucket].push(it);
    reasons[c.reason] = (reasons[c.reason] ?? 0) + 1;
  }
  const changes = [];
  if (apply.pick) for (const it of groups.pick) changes.push({ id: it.id, pick: true });
  if (apply.reject) for (const it of groups.reject) changes.push({ id: it.id, rating: -1 });
  return { groups, reasons, changes };
}

// Key S: keep this frame, reject the other undecided frames of its series.
export function chooseInSeries(items, current) {
  if (!current || current.series_id == null) return [];
  const changes = [{ id: current.id, pick: true }];
  for (const it of items) {
    if (it.series_id !== current.series_id || it.id === current.id) continue;
    if (it.rating != null || it.pick) continue; // the user's own decisions stay
    changes.push({ id: it.id, rating: -1 });
  }
  return changes;
}
