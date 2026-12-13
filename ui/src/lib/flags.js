// What the program noticed about a frame, as short readable reasons (loupe caption, tooltips, suggestions).
// All numbers come from the server (exposure and softness are measured on the thumbnail); the thresholds that
// turn them into flags are the server's sensitivity level, so the text here only explains a flag, it never decides one.

export const LEVELS = [
  { key: 'gentle', name: 'Gentle', hint: 'Flags only the clear cases' },
  { key: 'balanced', name: 'Balanced', hint: 'The default' },
  { key: 'strict', name: 'Strict', hint: 'Flags borderline frames too' },
];

// `tr(text, vars)`: the interface translator (components pass i18n's `t`); the default only fills in {placeholders}.
const fmt = (text, vars) => (vars ? text.replace(/\{(\w+)\}/g, (_, k) => vars[k] ?? `{${k}}`) : text);

const pct = (v) => (v < 0.01 ? '<1%' : Math.round(v * 100) + '%');
const ev1 = (v) => Math.abs(v).toFixed(1).replace(/\.0$/, '');

export function exposureText(it, tr = fmt) {
  if (it.flag_exp === 1) {
    return it.clip_hi != null && it.clip_hi >= 0.01
      ? tr('Overexposed: {p} of the frame is blown out', { p: pct(it.clip_hi) })
      : it.ev != null ? tr('Overexposed: very bright (+{ev} EV)', { ev: ev1(it.ev) }) : tr('Overexposed: very bright');
  }
  if (it.flag_exp === 2) return it.ev != null ? tr('Underexposed: {ev} EV below middle grey', { ev: ev1(it.ev) }) : tr('Underexposed');
  return '';
}

// A soft frame with one smeared direction is motion blur; equal softness in both directions is missed focus.
export function softText(it, tr = fmt) {
  if (!it.flag_soft) return '';
  return it.aniso != null && it.aniso < 0.5 ? tr('Motion blur: much softer than the sharpest frame of its series') : tr('Soft: much less sharp than the sharpest frame of its series');
}

// The blur flag from the face blur model (no sharper face in the frame) says what kind of blur it is.
export function blurText(it, tr = fmt) {
  if (it.blur_model && it.blur_note === 3) return it.blur_type === 2 ? tr('Blurry face: motion') : tr('Blurry face: missed focus');
  return tr('Blurry face');
}

export const isMotion = (it) => !!it.flag_soft && it.aniso != null && it.aniso < 0.5;

// [{ key, tone: 'bad' | 'warn', text }] in the order they are shown
export function reasons(it, tr = fmt) {
  const out = [];
  if (it.flag_eyes === 2) out.push({ key: 'eyes', tone: 'bad', text: tr('Eyes closed') });
  else if (it.flag_eyes === 1) out.push({ key: 'eyes', tone: 'warn', text: tr('Eyes possibly closed') });
  if (it.flag_blur) out.push({ key: 'blur', tone: 'bad', text: blurText(it, tr) });
  else if (it.blur_note === 2) out.push({ key: 'focus', tone: 'warn', text: it.blur_type === 2 ? tr('Check: a face looks moved next to a sharp one') : tr('Check focus: the main face is blurry, a smaller one is sharp') });
  if (it.flag_soft) out.push({ key: 'soft', tone: 'warn', text: softText(it, tr) });
  if (it.flag_exp) out.push({ key: 'exp', tone: 'warn', text: exposureText(it, tr) });
  return out;
}
