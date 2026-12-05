// Start-up animation: the five pieces of the logo fly in one by one, click into place (particles + a single water ripple
// per piece that bounces off the logo), the outlines keep waving, then the screen fades into the app. No sound.
// Shown once per browser tab session; any click or key skips it; skipped for "reduce motion".
import { META, ORDER } from './logo-data.js';

const VB = { x: 40, y: 60, w: 380, h: 390 };
const FLY = 560, GAP = 330, START = 250;                       // ms
const FINALE = START + (ORDER.length - 1) * GAP + FLY;         // the last piece lands
const HOLD = 900, FADE = 550;                                  // how long the finished logo stays, fade-out time
const GW = 180, GH = 185, DAMP = 0.962;                        // water grid and damping (short-lived ripples)
const RW = 2.2, R0 = 3, SPEED = 0.707;

const CSS = `
#splash{position:fixed;inset:0;z-index:99999;background:#f4f4f2;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:16px;
  transition:opacity ${FADE}ms ease;overflow:hidden;cursor:pointer}
#splash.out{opacity:0;pointer-events:none}
#splash .st{position:relative;width:min(56vmin,440px);aspect-ratio:1}
#splash svg,#splash canvas{position:absolute;inset:0;width:100%;height:100%}
#splash svg{overflow:visible}
#splash .w{inset:-60%;width:220%;height:220%;pointer-events:none}
#splash path{fill:#0a0a0a}
#splash .t{font:600 26px/1 'Segoe UI',system-ui,sans-serif;letter-spacing:.05em;color:#111;opacity:0;transform:translateY(8px);transition:opacity .6s,transform .6s}
#splash .t.on{opacity:1;transform:none}
`;

const rnd = (i, s) => { const v = Math.sin(i * 12.9898 + s * 78.233) * 43758.5453; return (v - Math.floor(v)) * 2 - 1; };
const ease = (t) => (t < 0 ? 0 : t > 1 ? 1 : t * t * (2.2 - 1.2 * t));            // slow start, hits at full speed
const ricker = (x) => (1 - (x * x) / (RW * RW)) * Math.exp(-(x * x) / (2 * RW * RW));

export function shouldSplash() {
  try {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return false;
    if (sessionStorage.getItem('restcull_splash')) return false;
    sessionStorage.setItem('restcull_splash', '1');
  } catch { /* storage blocked: show it anyway */ }
  return true;
}

export function runSplash(onDone) {
  const style = document.createElement('style'); style.textContent = CSS; document.head.append(style);
  const root = document.createElement('div'); root.id = 'splash';
  root.innerHTML = `<div class="st"><canvas class="w"></canvas><svg viewBox="${VB.x} ${VB.y} ${VB.w} ${VB.h}">${ORDER.map((k) => `<path id="sp-${k}"/>`).join('')}</svg><canvas class="f"></canvas></div><div class="t">Restcull</div>`;
  document.body.append(root);
  const water = root.querySelector('.w'), fx = root.querySelector('.f'), svg = root.querySelector('svg'), title = root.querySelector('.t');
  const wctx = water.getContext('2d'), ctx = fx.getContext('2d');
  const els = {}; ORDER.forEach((k) => (els[k] = root.querySelector('#sp-' + k)));
  const r = fx.getBoundingClientRect(), dpr = devicePixelRatio || 1; fx.width = r.width * dpr; fx.height = r.height * dpr;
  water.width = GW; water.height = GH;

  // --- water: height field, two buffers; landed pieces are walls; one outward Ricker pulse per piece
  const WR = { x: VB.x - 0.6 * VB.w, y: VB.y - 0.6 * VB.h, w: VB.w * 2.2, h: VB.h * 2.2 };
  let cur = new Float32Array(GW * GH), prev = new Float32Array(GW * GH), acc = 0;
  const wall = new Uint8Array(GW * GH), img = wctx.createImageData(GW, GH);
  const mk = document.createElement('canvas'); mk.width = GW; mk.height = GH; const mctx = mk.getContext('2d', { willReadFrequently: true });
  function addWall(k) {
    const m = META[k], sx = GW / WR.w, sy = GH / WR.h; let d = '';
    for (let i = 0; i < m.pts.length / 2; i++) d += (i ? 'L' : 'M') + m.pts[2 * i] + ' ' + m.pts[2 * i + 1];
    mctx.setTransform(sx, 0, 0, sy, -WR.x * sx, -WR.y * sy); mctx.fillStyle = '#000'; mctx.fill(new Path2D(d + 'Z'));
    const a = mctx.getImageData(0, 0, GW, GH).data, own = new Uint8Array(GW * GH);
    for (let i = 0; i < GW * GH; i++) if (a[i * 4 + 3] > 100) { own[i] = 1; wall[i] = 1; cur[i] = prev[i] = 0; }
    mctx.setTransform(1, 0, 0, 1, 0, 0); mctx.clearRect(0, 0, GW, GH);
    return own;
  }
  function splash(own, amp) {
    const d = new Float32Array(GW * GH).fill(1e9);
    for (let i = 0; i < d.length; i++) if (own[i]) d[i] = 0;
    for (let y = 1; y < GH - 1; y++) for (let x = 1; x < GW - 1; x++) { const i = y * GW + x; d[i] = Math.min(d[i], d[i - 1] + 1, d[i - GW] + 1, d[i - GW - 1] + 1.414, d[i - GW + 1] + 1.414); }
    for (let y = GH - 2; y > 0; y--) for (let x = GW - 2; x > 0; x--) { const i = y * GW + x; d[i] = Math.min(d[i], d[i + 1] + 1, d[i + GW] + 1, d[i + GW + 1] + 1.414, d[i + GW - 1] + 1.414); }
    for (let i = 0; i < d.length; i++) {
      if (wall[i] || d[i] > R0 + 4 * RW) continue;
      cur[i] -= amp * ricker(d[i] - R0);
      prev[i] -= amp * ricker(d[i] - R0 + SPEED);
    }
  }
  function stepWater(dt) {
    acc += dt;
    while (acc >= 1 / 60) {
      acc -= 1 / 60;
      for (let y = 1; y < GH - 1; y++) for (let x = 1; x < GW - 1; x++) {
        const i = y * GW + x;
        if (wall[i]) { prev[i] = 0; continue; }
        const e = Math.min(x, y, GW - 1 - x, GH - 1 - y), sp = e < 16 ? 0.7 + (0.3 * e) / 16 : 1;
        prev[i] = ((cur[i - 1] + cur[i + 1] + cur[i - GW] + cur[i + GW]) / 2 - prev[i]) * DAMP * sp;
      }
      const t = prev; prev = cur; cur = t;
    }
  }
  function drawWater() {
    const d = img.data;
    for (let y = 1; y < GH - 1; y++) for (let x = 1; x < GW - 1; x++) {
      const i = y * GW + x, s = (cur[i - 1] - cur[i + 1] + cur[i - GW] - cur[i + GW]) * 0.5, o = i * 4;
      if (s > 0) { d[o] = 20; d[o + 1] = 30; d[o + 2] = 50; d[o + 3] = Math.min(70, s * 22); }
      else { d[o] = 255; d[o + 1] = 255; d[o + 2] = 255; d[o + 3] = Math.min(220, -s * 70); }
    }
    wctx.putImageData(img, 0, 0);
  }

  // --- pieces, edges, particles
  function wobble(k, el, ph) {                                  // outline vertices move along their normals, forever
    const m = META[k], n = m.pts.length / 2, t = el / 1000, step = Math.floor(t * 14); let d = '';
    for (let i = 0; i < n; i++) {
      const w = 1.5 * (0.55 * Math.sin(i * 0.33 + t * 2.1 + ph) + 0.35 * Math.sin(i * 0.87 - t * 3.3 + ph * 2)) + 0.8 * rnd(i + ph * 7, step);
      d += (i ? 'L' : 'M') + (m.pts[2 * i] + m.nrm[2 * i] * w).toFixed(1) + ' ' + (m.pts[2 * i + 1] + m.nrm[2 * i + 1] * w).toFixed(1);
    }
    els[k].setAttribute('d', d + 'Z');
  }
  let parts = [], shake = 0; const landed = {};
  function land(k) {
    const m = META[k], n = m.pts.length / 2;
    for (let q = 0; q < 26; q++) {
      const i = (Math.random() * n) | 0, a = Math.atan2(m.nrm[2 * i + 1], m.nrm[2 * i]) + (Math.random() - 0.5) * 0.9, sp = 40 + Math.random() * 150;
      parts.push({ x: m.pts[2 * i], y: m.pts[2 * i + 1], vx: Math.cos(a) * sp, vy: Math.sin(a) * sp, life: 0, max: 0.35 + Math.random() * 0.45, r: 0.9 + Math.random() * 2.2, sq: Math.random() < 0.35 });
    }
    splash(addWall(k), k === 'pill' ? 1.5 : k === 'dot' ? 2.2 : 2.9);
    shake = 1;
  }

  let t0 = 0, last = 0, raf = 0, ending = false, finished = false;
  function finish() {
    if (ending) return; ending = true; root.classList.add('out');
    setTimeout(() => { finished = true; cancelAnimationFrame(raf); root.remove(); style.remove(); onDone?.(); }, FADE + 50);
  }
  function frame(now) {
    if (finished) return;
    if (!t0) t0 = now;
    const el = now - t0, dt = Math.min(0.05, (last ? now - last : 16) / 1000); last = now;
    ORDER.forEach((k, i) => {
      const e0 = el - START - i * GAP, m = META[k], [fx0, fy0, fr] = m.fly; let tx = 0, ty = 0, rot = 0, sc = 1, op = 1;
      if (e0 < 0) { tx = fx0; ty = fy0; rot = fr; op = 0; }
      else if (e0 < FLY) { const u = ease(e0 / FLY); tx = fx0 * (1 - u); ty = fy0 * (1 - u); rot = fr * (1 - u); op = Math.min(1, e0 / 90); }
      else { if (!landed[k]) { landed[k] = true; land(k); } const s = (e0 - FLY) / 1000; sc = 1 + (s < 0.5 ? 0.09 * Math.exp(-9 * s) * Math.cos(26 * s) : 0); }
      wobble(k, el, i * 1.7);
      els[k].style.opacity = op;
      els[k].setAttribute('transform', `translate(${tx} ${ty}) rotate(${rot} ${m.cx} ${m.cy}) translate(${m.cx} ${m.cy}) scale(${sc}) translate(${-m.cx} ${-m.cy})`);
    });
    shake = Math.max(0, shake - dt * 7);
    svg.style.transform = `translate(${(Math.random() - 0.5) * 5 * shake}px,${(Math.random() - 0.5) * 5 * shake}px)`;
    ctx.clearRect(0, 0, fx.width, fx.height);
    const s = fx.width / VB.w; parts = parts.filter((q) => (q.life += dt) < q.max);
    for (const q of parts) {
      q.vx *= 0.93; q.vy *= 0.93; q.vy += 90 * dt; q.x += q.vx * dt; q.y += q.vy * dt;
      const a = 1 - q.life / q.max, cx = ((q.x - VB.x) / VB.w) * fx.width, cy = ((q.y - VB.y) / VB.h) * fx.height, rr = q.r * s * a;
      ctx.globalAlpha = a; ctx.fillStyle = '#0a0a0a';
      if (q.sq) ctx.fillRect(cx - rr, cy - rr, rr * 2, rr * 2); else { ctx.beginPath(); ctx.arc(cx, cy, rr, 0, 7); ctx.fill(); }
    }
    ctx.globalAlpha = 1; stepWater(dt); drawWater();
    title.classList.toggle('on', el > FINALE + 150);
    if (el > FINALE + HOLD) finish();
    if (!finished) raf = requestAnimationFrame(frame);
  }
  root.addEventListener('click', finish);
  addEventListener('keydown', finish, { once: true });
  raf = requestAnimationFrame(frame);
}
