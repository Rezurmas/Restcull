// One shared tooltip for the whole interface: `use:tip={{ text, key }}` or `use:tip={'text'}`.
// It shows the name of a control and its shortcut, on hover after a short wait and at once on keyboard focus.
// Moving from one control to its neighbour while a tooltip is up shows the next one without the wait (Windows, macOS).
// Styles: .tip in theme.css.
const WAIT = 450; // ms before the first tooltip
const WARM = 400; // ms after one hides during which the next shows at once

let el = null;
let owner = null;
let timer = 0;
let hiddenAt = 0;

function box() {
  if (!el) {
    el = document.createElement('div');
    el.className = 'tip';
    el.setAttribute('role', 'tooltip');
    document.body.appendChild(el);
    // anything that moves the page under the pointer takes the tooltip away
    addEventListener('scroll', () => hide(), true);
    addEventListener('keydown', () => hide(), true);
  }
  return el;
}

const norm = (p) => (typeof p === 'string' ? { text: p } : p || {});

function fill(p) {
  const b = box();
  b.textContent = p.text || '';
  if (p.key) {
    // 'Ctrl+Z' -> Ctrl, Z; a lone '+' or '-' stays one key
    const keys = p.key.length > 1 ? p.key.split('+').filter(Boolean) : [p.key];
    for (const k of keys) {
      const kb = document.createElement('kbd');
      kb.textContent = k;
      b.appendChild(kb);
    }
  }
}

function place(node) {
  const b = box();
  const r = node.getBoundingClientRect();
  const w = b.offsetWidth, h = b.offsetHeight;
  let top = r.bottom + 6;
  if (top + h > innerHeight - 6) top = r.top - h - 6; // no room below: above
  let left = r.left + r.width / 2 - w / 2;
  left = Math.max(6, Math.min(innerWidth - w - 6, left));
  b.style.left = `${Math.round(left)}px`;
  b.style.top = `${Math.round(top)}px`;
}

function show(node, p, now) {
  if (!p.text) return;
  owner = node;
  fill(p);
  const b = box();
  b.classList.toggle('now', now);
  b.classList.add('on');
  place(node);
}

function hide(node) {
  clearTimeout(timer);
  if (node && owner !== node) return;
  if (owner) hiddenAt = performance.now();
  owner = null;
  el?.classList.remove('on');
}

export function tip(node, params) {
  let p = norm(params);
  const enter = () => {
    clearTimeout(timer);
    const warm = owner !== null || performance.now() - hiddenAt < WARM;
    if (warm) show(node, p, true);
    else timer = setTimeout(() => show(node, p, false), WAIT);
  };
  const leave = () => hide(node);
  const focus = () => { if (node.matches(':focus-visible')) show(node, p, true); };
  node.addEventListener('pointerenter', enter);
  node.addEventListener('pointerleave', leave);
  node.addEventListener('pointerdown', leave);
  node.addEventListener('focus', focus);
  node.addEventListener('blur', leave);
  return {
    update(next) {
      p = norm(next);
      if (owner === node) { if (p.text) { fill(p); place(node); } else hide(node); }
    },
    destroy() {
      hide(node);
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('pointerleave', leave);
      node.removeEventListener('pointerdown', leave);
      node.removeEventListener('focus', focus);
      node.removeEventListener('blur', leave);
    },
  };
}
