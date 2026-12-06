// Start-up animation: the five pieces of the logo fly in one by one, click into place (particles + a single water ripple
// per piece that bounces off the logo), the outlines keep waving, then the screen fades into the app. No sound.
// Shown once per browser tab session; any click or key skips it; skipped for "reduce motion".
import { META, ORDER } from './logo-data.js';
import fontUrl from './TokyoMatcha.ttf?url';       // Tokyo Matcha by Khurasan Studio, free for personal and commercial use

const VB = { x: 40, y: 60, w: 380, h: 390 };
const FLY = 560, GAP = 330, START = 250;                       // ms
const FINALE = START + (ORDER.length - 1) * GAP + FLY;         // the last piece lands
const FADE = 550;                                              // fade-out time
const GW = 180, GH = 185, DAMP = 0.962;                        // water grid and damping (short-lived ripples)
const RW = 2.2, R0 = 3, SPEED = 0.707;

const clamp01 = (v) => Math.max(0, Math.min(1, v));
const CSS = `
@font-face{font-family:TMatcha;src:url(${fontUrl}) format('truetype')}
#splash{position:fixed;inset:0;z-index:99999;background:#f4f4f2;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:0;
  transition:opacity ${FADE}ms ease;overflow:hidden;cursor:pointer}
#splash.out{opacity:0;pointer-events:none}
#splash .st{position:relative;width:min(56vmin,440px);aspect-ratio:1}
#splash svg,#splash canvas{position:absolute;inset:0;width:100%;height:100%}
#splash svg{overflow:visible}
#splash .w{inset:-60%;width:220%;height:220%;pointer-events:none}
#splash path{fill:#0a0a0a}
#splash .tb{position:relative;width:min(56vmin,440px);aspect-ratio:1/.34;margin-top:-6px}
#splash .tb canvas{position:absolute;inset:0;width:100%;height:100%}
#splash .tb .tw{inset:-30% -12%;width:124%;height:160%;pointer-events:none}
#splash .tb .tl{filter:url(#sp-jag)}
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
  root.innerHTML = `<div class="st"><canvas class="w"></canvas><svg viewBox="${VB.x} ${VB.y} ${VB.w} ${VB.h}">${ORDER.map((k) => `<path id="sp-${k}"/>`).join('')}</svg><canvas class="f"></canvas></div><div class="tb"><canvas class="tw"></canvas><canvas class="tl"></canvas></div><svg width="0" height="0" style="position:absolute"><filter id="sp-jag" x="-5%" y="-20%" width="110%" height="140%"><feTurbulence id="sp-jt" type="fractalNoise" baseFrequency=".09" numOctaves="2" seed="1"/><feDisplacementMap id="sp-jd" in="SourceGraphic" scale="3"/></filter></svg>`;
  document.body.append(root);
  const water = root.querySelector('.w'), fx = root.querySelector('.f'), svg = root.querySelector('svg');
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

const TXT = 'Restcull';
const jt = root.querySelector('#sp-jt'), jd = root.querySelector('#sp-jd');
const tbox = root.querySelector('.tb'), lc = root.querySelector('.tl'), lctx = lc.getContext('2d');
const twc = root.querySelector('.tw'), twctx = twc.getContext('2d');
let fontReady = false;
let TW = 0, TH = 0, FS = 0, DPR = 1, BASE = 0, glyphs = [];
const T_START = 300, T_GAP = 230, T_LIFT = 750, T_REL = 900, T_DONE = 2100, T_RISE = 1700;   // slower and more overlapping = smoother
// fine simulation covering the title strip plus a margin (cells ~ TW/260 px)
const TS = { cs: 1, gw: 0, gh: 0, x0: 0, y0: 0, cur: null, prev: null, wall: null, acc: 0, img: null, mk: null, mctx: null };
function sizeTitle() {
  const tr = tbox.getBoundingClientRect(); DPR = devicePixelRatio || 1; TW = tr.width; TH = tr.height;
  lc.width = Math.round(TW * DPR); lc.height = Math.round(TH * DPR);
  FS = TW * .16; BASE = TH * .66;
  lctx.setTransform(DPR, 0, 0, DPR, 0, 0); lctx.font = `${FS}px TMatcha`;
  const gap = FS * .05, ws = [...TXT].map(ch => lctx.measureText(ch).width), total = ws.reduce((a, b) => a + b, 0) + gap * (TXT.length - 1);
  let x = TW / 2 - total / 2; glyphs = [...TXT].map((ch, i) => { const g = { ch, w: ws[i], x: x + ws[i] / 2, lift: false, rel: false, done: false, own: null }; x += ws[i] + gap; return g; });
  TS.cs = TW / 260; TS.x0 = -.12 * TW; TS.y0 = -.3 * TH; TS.gw = Math.round(TW * 1.24 / TS.cs); TS.gh = Math.round(TH * 1.6 / TS.cs);
  const n = TS.gw * TS.gh; TS.cur = new Float32Array(n); TS.prev = new Float32Array(n); TS.wall = new Uint8Array(n); TS.acc = 0;
  twc.width = TS.gw; twc.height = TS.gh; TS.img = twctx.createImageData(TS.gw, TS.gh);
  TS.mk = TS.mk || document.createElement('canvas'); TS.mk.width = TS.gw; TS.mk.height = TS.gh; TS.mctx = TS.mk.getContext('2d', { willReadFrequently: true });
}
function titleReset() { sizeTitle(); lctx.clearRect(0, 0, lc.width, lc.height); twctx.clearRect(0, 0, twc.width, twc.height); }
function glyphCells(g) {                                    // cells of the title simulation covered by the glyph
  const m = TS.mctx, k = 1 / TS.cs;
  m.setTransform(k, 0, 0, k, -TS.x0 * k, -TS.y0 * k); m.font = `${FS}px TMatcha`; m.fillStyle = '#000'; m.textBaseline = 'alphabetic';
  m.fillText(g.ch, g.x - g.w / 2, BASE);
  const a = m.getImageData(0, 0, TS.gw, TS.gh).data, own = new Uint8Array(TS.gw * TS.gh);
  for (let i = 0; i < own.length; i++) if (a[i * 4 + 3] > 90) own[i] = 1;
  m.setTransform(1, 0, 0, 1, 0, 0); m.clearRect(0, 0, TS.gw, TS.gh); return own;
}
const TRW = 4.2, TR0 = 3.5, TSPEED = .707;                   // ring width / start distance (cells) of the single wave each letter sends out
const tricker = x => (1 - x * x / (TRW * TRW)) * Math.exp(-x * x / (2 * TRW * TRW));
function titleRing(own, amp) {                               // one outward ring that follows the letter outline (chamfer distance transform)
  const { gw, gh, cur, prev, wall } = TS, d = new Float32Array(gw * gh).fill(1e9);
  for (let i = 0; i < d.length; i++) if (own[i]) d[i] = 0;
  for (let y = 1; y < gh - 1; y++) for (let x = 1; x < gw - 1; x++) { const i = y * gw + x; d[i] = Math.min(d[i], d[i - 1] + 1, d[i - gw] + 1, d[i - gw - 1] + 1.414, d[i - gw + 1] + 1.414); }
  for (let y = gh - 2; y > 0; y--) for (let x = gw - 2; x > 0; x--) { const i = y * gw + x; d[i] = Math.min(d[i], d[i + 1] + 1, d[i + gw] + 1, d[i + gw + 1] + 1.414, d[i + gw - 1] + 1.414); }
  for (let i = 0; i < d.length; i++) {
    if (wall[i] || own[i] || d[i] > TR0 + 4 * TRW) continue;
    cur[i] -= amp * tricker(d[i] - TR0); prev[i] -= amp * tricker(d[i] - TR0 + TSPEED);
  }
}
function stepTitleWater(dt) {
  const { gw, gh, cur, prev, wall } = TS; TS.acc += dt;
  while (TS.acc >= 1 / 60) {
    TS.acc -= 1 / 60;
    for (let y = 1; y < gh - 1; y++) for (let x = 1; x < gw - 1; x++) {
      const i = y * gw + x; if (wall[i]) { prev[i] = 0; continue; }
      const e = Math.min(x, y, gw - 1 - x, gh - 1 - y), sp = e < 14 ? .72 + .28 * e / 14 : 1;
      prev[i] = ((cur[i - 1] + cur[i + 1] + cur[i - gw] + cur[i + gw]) / 2 - prev[i]) * .966 * sp;
    }
    const t = TS.prev; TS.prev = TS.cur; TS.cur = t;
  }
}
function drawTitleWater() {
  const { gw, gh, cur } = TS, d = TS.img.data;
  for (let y = 1; y < gh - 1; y++) for (let x = 1; x < gw - 1; x++) {
    const i = y * gw + x, s = (cur[i - 1] - cur[i + 1] + cur[i - gw] - cur[i + gw]) * .5, o = i * 4;
    if (s > 0) { d[o] = 20; d[o + 1] = 30; d[o + 2] = 50; d[o + 3] = Math.min(170, s * 60); } else { d[o] = d[o + 1] = d[o + 2] = 255; d[o + 3] = Math.min(255, -s * 160); }
  }
  twctx.putImageData(TS.img, 0, 0);
}
const sm = (u) => u * u * (3 - 2 * u);
function titleCore(el, dt) {
  if (!fontReady) return;
  lctx.setTransform(DPR, 0, 0, DPR, 0, 0); lctx.clearRect(0, 0, TW, TH);
  jt.setAttribute('seed', 1 + Math.floor(el / 1000 * 14) % 997); jd.setAttribute('scale', (TW / 560 * 3.2).toFixed(2));
  const t = el - (FINALE + T_START); if (t < 0) return;
  const { cur, prev, wall } = TS;
  lctx.font = `${FS}px TMatcha`; lctx.textBaseline = 'alphabetic'; lctx.lineJoin = 'round';
  glyphs.forEach((g, i) => {
    const ti = t - i * T_GAP; if (ti < 0) return;
    if (!g.own) g.own = glyphCells(g);
    if (ti < T_LIFT + T_REL) {                               // 1. the liquid rises in the shape of the letter, 2. then sinks back slowly (the sim spreads it over the edges)
      const h = ti < T_LIFT ? sm(ti / T_LIFT) : 1 - sm((ti - T_LIFT) / T_REL), v = 6 * h;
      for (let k = 0; k < g.own.length; k++) if (g.own[k]) { cur[k] = v; prev[k] = v; }
    }
    if (ti >= T_LIFT && !g.rel) { g.rel = true; titleRing(g.own, 3.4); }                       // the liquid starts running off: one wave along the outline
    if (ti >= T_DONE && !g.done) { g.done = true; for (let k = 0; k < g.own.length; k++) if (g.own[k]) { wall[k] = 1; cur[k] = prev[k] = 0; } }
    const u = clamp01(ti / T_RISE), up = sm(u);
    const wet = 8 * (1 - sm(clamp01((u - .35) / .6)));                                         // wet film hugging the outline, shrinking
    const blur = 7 * Math.pow(1 - clamp01(u * 1.15), 1.6), scl = .94 + .06 * up, gray = Math.round(150 - 140 * Math.pow(u, 1.2));
    lctx.save(); lctx.translate(g.x, BASE - FS * .37); lctx.scale(scl, scl); lctx.translate(-g.x, -(BASE - FS * .37));
    if (wet > .3 && u > .3) { lctx.filter = 'blur(1.2px)'; lctx.lineWidth = wet * 2; lctx.strokeStyle = `rgba(80,88,105,${.2 * (1 - u * .6)})`; lctx.strokeText(g.ch, g.x - g.w / 2, BASE); }
    lctx.filter = blur > .3 ? `blur(${blur.toFixed(1)}px)` : 'none';
    lctx.globalAlpha = .15 + .85 * clamp01(u * 1.6); lctx.fillStyle = `rgb(${gray},${gray},${Math.min(255, gray + 2)})`;
    lctx.shadowColor = `rgba(0,0,0,${.3 * up})`; lctx.shadowBlur = 8 * up; lctx.shadowOffsetY = 3 * up;
    lctx.fillText(g.ch, g.x - g.w / 2, BASE);
    lctx.restore();
  });
  stepTitleWater(dt); drawTitleWater();
}
const TITLE_END = T_START + (TXT.length - 1) * T_GAP + T_RISE + 600;       // ms after the logo has landed

  document.fonts.load('40px TMatcha').catch(() => {}).then(() => { fontReady = true; sizeTitle(); });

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
    titleCore(el, dt);
    if (el > FINALE + TITLE_END) finish();
    if (!finished) raf = requestAnimationFrame(frame);
  }
  root.addEventListener('click', finish);
  addEventListener('keydown', finish, { once: true });
  raf = requestAnimationFrame(frame);
}
