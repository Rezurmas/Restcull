// Interface language (English, Polish). The English text is the key: `t('Browse…')` gives the Polish text when the
// language is Polish and a translation exists, otherwise the English text itself, so a missing translation is never
// blank. `{name}` in a text is replaced from `vars`. Plural forms: `tn(n, 'one', 'few', 'many')` (Polish needs three).
import { PL } from './pl.js';

const KEY = 'restcull.lang';
function initial() {
  try {
    const s = localStorage.getItem(KEY);
    if (s === 'en' || s === 'pl') return s;
  } catch {}
  return typeof navigator !== 'undefined' && /^pl\b/i.test(navigator.language || '') ? 'pl' : 'en';
}

class I18n {
  lang = $state(initial());
  set(l) {
    this.lang = l === 'pl' ? 'pl' : 'en';
    try { localStorage.setItem(KEY, this.lang); } catch {}
    if (typeof document !== 'undefined') document.documentElement.lang = this.lang;
  }
  toggle() { this.set(this.lang === 'pl' ? 'en' : 'pl'); }
}
export const i18n = new I18n();
if (typeof document !== 'undefined') document.documentElement.lang = i18n.lang;

export function t(text, vars) {
  let out = (i18n.lang === 'pl' && PL[text]) || text;
  if (vars) out = out.replace(/\{(\w+)\}/g, (_, k) => (vars[k] ?? `{${k}}`));
  return out;
}

/** Chooses the plural form for n: English one/many; Polish one (1), few (2-4, not 12-14), many (the rest). */
export function plural(n, one, few, many, lang = i18n.lang) {
  if (lang !== 'pl') return n === 1 ? one : (many ?? few);
  const a = Math.abs(n), m10 = a % 10, m100 = a % 100;
  if (a === 1) return one;
  if (m10 >= 2 && m10 <= 4 && !(m100 >= 12 && m100 <= 14)) return few;
  return many;
}
