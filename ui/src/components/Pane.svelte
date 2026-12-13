<script>
  // One photo in the loupe: fitted to its box, face boxes on top, zoom to a face with a spring,
  // and the thumbnail standing in, at the exact size of the photo, until the 2048 px preview arrives.
  import { Spring } from 'svelte/motion';
  import { app } from '../lib/app.svelte.js';
  import { fitRect, zoomTransform } from '../grid.js';
  import { reduced } from '../lib/motion.js';
  import { compoSummary, guideLines } from '../lib/compo.js';
  import { t, i18n } from '../lib/i18n.svelte.js';

  let { ph, W, H, boxes = false } = $props();

  const fit = $derived(fitRect(W, H, ph.width, ph.height));
  const faces = $derived(app.faces[ph.id]?.faces ?? []);
  const zf = $derived(app.zoomTrack == null ? null : faces.find((f) => f.track === app.zoomTrack));
  const target = $derived(zoomTransform(fit, W, H, zf ? zf.box : null));
  const z = new Spring({ s: 1, tx: 0, ty: 0 }, { stiffness: 0.16, damping: 0.78 });
  $effect(() => { z.set(target, { instant: reduced() }); });

  // composition overlay (K): null when off; `missing` when the photo was analysed without the composition models
  const fetched = $derived(app.faces[ph.id]);
  const comp = $derived(app.showCompo ? compoSummary(fetched?.compo) : null);
  const missing = $derived(app.showCompo && !comp && fetched && 'photo_id' in fetched);
  const lines = $derived(comp ? guideLines(comp.guide) : null);
  const num = (v, d = 1) => { const s = v.toFixed(d); return i18n.lang === 'pl' ? s.replace('.', ',') : s; };

  let loaded = $state(false);
  $effect(() => { ph.id; loaded = false; });
</script>

<div class="zw" style="left:{fit.left}px;top:{fit.top}px;width:{fit.w}px;height:{fit.h}px;transform:translate({z.current.tx}px,{z.current.ty}px) scale({z.current.s})">
  <img class="lo" src="/api/thumb/{ph.id}" alt="" aria-hidden="true" />
  {#key ph.id}
    {@const id = ph.id}
    <img class="hi" class:in={loaded} src="/api/preview/{id}" alt={ph.name} onload={() => id === ph.id && (loaded = true)} />
  {/key}
  {#if boxes}
    {#each faces as f, i (f.idx)}
      <div class="fb e{f.eyes_flag}" class:blur={f.blur_flag === 1} class:check={f.blur_note === 2} class:dof={f.blur_note === 1}
        style="left:{f.box[0] * 100}%;top:{f.box[1] * 100}%;width:{f.box[2] * 100}%;height:{f.box[3] * 100}%;border-width:{2 / z.current.s}px;--i:{i}"></div>
    {/each}
  {/if}
  {#if comp}
    <svg class="cg" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      {#each lines.v as x}<line x1={x * 100} y1="0" x2={x * 100} y2="100" />{/each}
      {#each lines.h as y}<line x1="0" y1={y * 100} x2="100" y2={y * 100} />{/each}
      {#if comp.horizon}
        <line class="hz" class:tilted={comp.tilted} x1={comp.horizon[0] * 100} y1={comp.horizon[1] * 100} x2={comp.horizon[2] * 100} y2={comp.horizon[3] * 100} />
      {/if}
    </svg>
    {#if comp.subject}
      <div class="subj" style="left:{comp.subject[0] * 100}%;top:{comp.subject[1] * 100}%;transform:translate(-50%,-50%) scale({1 / z.current.s})"></div>
    {/if}
  {/if}
</div>
{#if comp || missing}
  <div class="cnote" style="left:{fit.left + 8}px;top:{fit.top + 8}px" data-t="compo-note">
    {#if comp}
      {#if comp.score != null}<b>{t('composition {s}/5', { s: num(comp.score) })}</b>{/if}
      {#if comp.rules.length}
        {#each comp.rules as r (r.key)}<span>{t(r.name)} {Math.round(r.p * 100)}%</span>{/each}
      {:else}<span>{t('no clear composition rule')}</span>{/if}
      {#if comp.tilted}<span class="warn">{t('horizon tilted {d}°', { d: num(Math.abs(comp.tilt)) })}</span>{/if}
    {:else}<span>{t('Composition is not analysed for this photo')}</span>{/if}
  </div>
{/if}

<style>
  .zw { position: absolute; transform-origin: 0 0; will-change: transform; }
  img { position: absolute; inset: 0; width: 100%; height: 100%; display: block; }
  .hi { opacity: 0; transition: opacity var(--t-med) var(--ease-out); }
  .hi.in { opacity: 1; }
  .fb { position: absolute; box-sizing: border-box; border: 2px solid; border-radius: 3px; pointer-events: none; transition: border-color var(--t-med);
    animation: fb-in var(--t-med) var(--ease-out) backwards; animation-delay: calc(var(--i, 0) * var(--t-instant) / 3); }
  @keyframes fb-in { from { opacity: 0; } }
  .fb.e0 { border-color: var(--ok); } .fb.e1 { border-color: var(--warn); } .fb.e2 { border-color: var(--bad); } .fb.e3 { border-color: var(--text-faint); }
  .fb.blur { border-style: dashed; }
  /* face blur model: "check" (main face blurry next to a sharper one, or directional blur) and "out of the focal plane" */
  .fb.check { border-style: dashed; box-shadow: 0 0 0 2px var(--warn); }
  .fb.dof { border-style: dotted; opacity: 0.55; }
  .cg { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; overflow: visible; }
  .cg line { stroke: rgb(255 255 255 / 0.55); stroke-width: 1; vector-effect: non-scaling-stroke; filter: drop-shadow(0 0 1px rgb(0 0 0 / 0.7)); }
  .cg line.hz { stroke: var(--ok); stroke-dasharray: 6 4; stroke-width: 1.5; }
  .cg line.hz.tilted { stroke: var(--warn); }
  .subj { position: absolute; width: 14px; height: 14px; border-radius: 50%; border: 2px solid #fff; box-shadow: 0 0 0 1px rgb(0 0 0 / 0.6); pointer-events: none; }
  .cnote { position: absolute; display: flex; flex-wrap: wrap; gap: 4px 8px; max-width: min(70%, 520px); padding: 5px 9px; border-radius: 6px;
    background: rgb(0 0 0 / 0.62); color: #fff; font-size: 12px; line-height: 1.35; pointer-events: none; }
  .cnote span { opacity: 0.9; }
  .cnote .warn { color: var(--warn); opacity: 1; }
</style>
