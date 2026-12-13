<script>
  // One photo at its real pixels (zoom 100 %). Drag to pan, wheel to zoom towards the pointer, double click
  // to go back to the whole photo, minimap in the corner. The view (app.zv) is shared, so with two frames
  // side by side, or after moving to the next frame, both look at the same spot.
  import { app } from '../lib/app.svelte.js';
  import { glide, fling, cancelGlide } from '../lib/motion.js';
  import { t } from '../lib/i18n.svelte.js';

  let { ph, W, H } = $props();

  const dpr = typeof devicePixelRatio === 'number' && devicePixelRatio > 0 ? devicePixelRatio : 1;
  const nw = $derived(ph.width || 1);
  const nh = $derived(ph.height || 1);
  const fitS = $derived(Math.min(W / nw, H / nh));
  const maxS = $derived(Math.max(4 / dpr, fitS));
  const s = $derived(clampS(app.zv.s > 0 ? app.zv.s : 1 / dpr));

  function clampS(v) { return Math.min(maxS, Math.max(fitS, v)); }

  // the view centre, kept inside the photo (centred on an axis where the photo is smaller than the box)
  function clampC(c, view, size) {
    const half = view / (2 * size);
    return half >= 0.5 ? 0.5 : Math.min(1 - half, Math.max(half, c));
  }
  const cx = $derived(clampC(app.zv.cx, W, nw * s));
  const cy = $derived(clampC(app.zv.cy, H, nh * s));
  const left = $derived(W / 2 - cx * nw * s);
  const top = $derived(H / 2 - cy * nh * s);
  const zoomed = $derived(s > fitS * 1.01);

  // per-photo state: derived from the id, so a new photo never shows the previous one's "loaded" for a frame
  let okId = $state(null);
  let badId = $state(null);
  const loaded = $derived(okId === ph.id);
  const failed = $derived(badId === ph.id);

  let dragging = $state(false);
  let drag = null;
  let pts = []; // the last 100 ms of pointer positions: how fast the hand was moving when it let go
  function down(e) {
    if (e.button !== 0) return;
    cancelGlide();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, y: e.clientY, cx, cy };
    pts = [{ t: performance.now(), x: e.clientX, y: e.clientY }];
    dragging = true;
  }
  function move(e) {
    if (!drag) return;
    const now = performance.now(); // not e.timeStamp: coalesced and synthetic events carry odd stamps
    pts.push({ t: now, x: e.clientX, y: e.clientY });
    while (pts.length > 2 && now - pts[0].t > 100) pts.shift();
    app.zv = { s, cx: drag.cx - (e.clientX - drag.x) / (nw * s), cy: drag.cy - (e.clientY - drag.y) / (nh * s) };
  }
  // letting go while the hand moves: the view coasts on and slows down (it stops at the edge of the photo, no bounce)
  function up(e) {
    const was = drag;
    drag = null;
    dragging = false;
    if (!was || pts.length < 2 || e?.type === 'pointercancel') return;
    const a = pts[0], b = pts.at(-1), dt = b.t - a.t;
    if (dt < 8 || performance.now() - b.t > 60) return; // the hand had already stopped
    let vx = (b.x - a.x) / dt, vy = (b.y - a.y) / dt; // px per ms of the pointer
    if (Math.hypot(vx, vy) < 0.2) return;
    fling((ms) => {
      const k = Math.exp(-ms / 260);
      vx *= k; vy *= k;
      if (Math.hypot(vx, vy) < 0.02) return false;
      const nx = app.zv.cx - (vx * ms) / (nw * s), ny = app.zv.cy - (vy * ms) / (nh * s);
      const ox = clampC(nx, W, nw * s), oy = clampC(ny, H, nh * s);
      if (ox !== nx) vx = 0;
      if (oy !== ny) vy = 0;
      app.zv = { s, cx: ox, cy: oy };
    });
  }

  // zoom towards a point (box coordinates): the image point under it stays under it
  function zoomAt(mx, my, factor) {
    const ns = clampS(s * factor);
    const ix = (mx - left) / s, iy = (my - top) / s;
    const l = mx - ix * ns, t = my - iy * ns;
    app.zv = { s: ns, cx: (W / 2 - l) / (nw * ns), cy: (H / 2 - t) / (nh * ns) };
  }
  function wheel(node) {
    const f = (e) => {
      e.preventDefault();
      cancelGlide();
      const r = node.getBoundingClientRect();
      zoomAt(e.clientX - r.left, e.clientY - r.top, Math.exp(-e.deltaY * (e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1) * 0.0015));
    };
    node.addEventListener('wheel', f, { passive: false });
    return { destroy: () => node.removeEventListener('wheel', f) };
  }
  // a double click glides to the whole photo or to 100 % under the pointer instead of jumping
  function dbl(e) {
    const r = e.currentTarget.getBoundingClientRect();
    const mx = e.clientX - r.left, my = e.clientY - r.top;
    const s0 = s, cx0 = cx, cy0 = cy;
    let s1, cx1, cy1;
    if (zoomed) { s1 = fitS; cx1 = 0.5; cy1 = 0.5; }
    else {
      s1 = clampS(1 / dpr);
      const ix = (mx - left) / s0, iy = (my - top) / s0; // image point under the pointer stays under it
      cx1 = (W / 2 - (mx - ix * s1)) / (nw * s1);
      cy1 = (H / 2 - (my - iy * s1)) / (nh * s1);
    }
    glide((t) => { app.zv = { s: s0 + (s1 - s0) * t, cx: cx0 + (cx1 - cx0) * t, cy: cy0 + (cy1 - cy0) * t }; }, 240);
  }

  // minimap
  const MW = 150;
  const mh = $derived(MW * nh / nw);
  const view = $derived({
    x: Math.max(0, cx - W / (2 * nw * s)), y: Math.max(0, cy - H / (2 * nh * s)),
    w: Math.min(1, W / (nw * s)), h: Math.min(1, H / (nh * s)),
  });
  function mapPoint(e) {
    cancelGlide();
    const r = e.currentTarget.getBoundingClientRect();
    app.zv = { s, cx: (e.clientX - r.left) / r.width, cy: (e.clientY - r.top) / r.height };
  }
  let mapDrag = false;
  // closing the view (or leaving 100 %) must not leave a glide writing the shared view
  $effect(() => () => cancelGlide());
</script>

<div class="box" class:dragging use:wheel onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} ondblclick={dbl} onclick={(e) => e.stopPropagation()} role="presentation" data-t="zoom100">
  <div class="im" style="width:{nw}px;height:{nh}px;transform:translate({left}px,{top}px) scale({s})">
    {#if !loaded}<img class="lo" src="/api/preview/{ph.id}" alt="" aria-hidden="true" draggable="false" />{/if}
    {#key ph.id}
      {@const id = ph.id}
      <img class="hi" class:in={loaded} src="/api/full/{id}" alt={ph.name} draggable="false"
        onload={() => id === ph.id && (okId = id)} onerror={() => id === ph.id && (badId = id)} />
    {/key}
  </div>
  {#if !loaded && !failed}<span class="note">{t('loading full size…')}</span>{/if}
  {#if failed}<span class="note bad">{t('no full-size image for this file, showing the preview')}</span>{/if}
  {#if zoomed}
    <div class="map" style="width:{MW}px;height:{mh}px" onpointerdown={(e) => { e.stopPropagation(); mapDrag = true; e.currentTarget.setPointerCapture(e.pointerId); mapPoint(e); }}
      onpointermove={(e) => mapDrag && mapPoint(e)} onpointerup={() => (mapDrag = false)} onpointercancel={() => (mapDrag = false)} ondblclick={(e) => e.stopPropagation()} role="presentation">
      <img src="/api/thumb/{ph.id}" alt="" draggable="false" />
      <i style="left:{view.x * 100}%;top:{view.y * 100}%;width:{view.w * 100}%;height:{view.h * 100}%"></i>
    </div>
  {/if}
  <span class="pct" data-t="zoompct">{Math.round(s * dpr * 100)}%</span>
</div>

<style>
  .box { position: absolute; inset: 0; overflow: hidden; cursor: grab; touch-action: none; user-select: none; }
  .box.dragging { cursor: grabbing; }
  .im { position: absolute; left: 0; top: 0; transform-origin: 0 0; will-change: transform; }
  .im img { position: absolute; inset: 0; width: 100%; height: 100%; display: block; pointer-events: none; }
  .hi { opacity: 0; transition: opacity var(--t-med) var(--ease-out); image-rendering: auto; }
  .hi.in { opacity: 1; }
  .note { position: absolute; left: 12px; top: 12px; font-size: 12px; padding: 3px 9px; border-radius: var(--r-pill); background: rgba(0, 0, 0, .65); color: var(--text-dim); }
  .note.bad { color: var(--bad); }
  .pct { position: absolute; right: 12px; top: 12px; font-size: 12px; padding: 3px 9px; border-radius: var(--r-pill); background: rgba(0, 0, 0, .65); color: var(--text-dim); font-variant-numeric: tabular-nums; pointer-events: none; }
  .map { position: absolute; right: 12px; bottom: 12px; border: 1px solid var(--line-strong); border-radius: var(--r-sm); overflow: hidden; background: #000; cursor: crosshair; box-shadow: var(--shadow-pop); }
  .map img { width: 100%; height: 100%; display: block; opacity: .75; pointer-events: none; }
  .map i { position: absolute; border: 1.5px solid var(--accent); background: var(--accent-soft); pointer-events: none; box-sizing: border-box; }
</style>
