<script>
  // The bar at the bottom: what the program is doing in the background (with the time left), where the cursor is,
  // and the view settings used while culling: sort, series, auto-advance, thumbnail size.
  import { app, THUMB } from '../lib/app.svelte.js';
  import { SORTS } from '../lib/filter.js';
  import { fade } from 'svelte/transition';
  import { fdur } from '../lib/motion.js';
  import { tip } from '../lib/tip.js';
  import { t } from '../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  let { working = false, busy = false, phases = {} } = $props();
  const p = $derived(app.progress);
  const pct = $derived(p && p.total > 0 ? Math.min(100, (100 * p.done) / p.total) : 0);
  const open = $derived(app.dirId !== null);

  // time left from the speed since the phase started (shown once there is enough to go on)
  let start = { phase: '', at: 0, done: 0 };
  let now = $state(performance.now());
  $effect(() => {
    if (!busy) return;
    const id = setInterval(() => (now = performance.now()), 1000);
    return () => clearInterval(id);
  });
  const eta = $derived.by(() => {
    if (!busy || !p) return '';
    const at = performance.now();
    if (start.phase !== p.phase || p.done < start.done) start = { phase: p.phase, at, done: p.done };
    void now;
    const secs = (at - start.at) / 1000, did = p.done - start.done;
    if (secs < 3 || did <= 0) return '';
    const left = Math.round(((p.total - p.done) * secs) / did);
    if (left < 1) return '';
    return left < 60 ? t('about {n} s left', { n: left }) : t('about {n} min left', { n: Math.ceil(left / 60) });
  });

  // the counts of a scan (other phases send only done / total)
  const summary = $derived(p?.finished && p.new != null
    ? [t('new') + ' ' + p.new, t('changed') + ' ' + p.changed, t('unchanged') + ' ' + p.unchanged, t('missing') + ' ' + p.missing,
       t('skipped') + ' ' + p.skipped, t('errors') + ' ' + p.failed].concat(p.imported ? [t('marks taken from .xmp') + ' ' + p.imported] : []).join(', ')
    : '');
</script>

<footer class="status" data-t="statusbar">
  <div class="left">
    {#if app.setupMsg}
      <span class="setup" in:fade={{ duration: fdur(200) }} use:tip={app.setupMsg} data-t="setup">{app.setupMsg}</span>
    {:else if working && busy}
      <span class="job" in:fade={{ duration: fdur(200) }} role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin="0" aria-valuemax="100" aria-label={t(phases[p.phase])} data-t="progress">
        <span class="spin" aria-hidden="true"></span>
        {t(phases[p.phase])} <b>{p.done} / {p.total}</b>
        <span class="mini"><span style="transform: scaleX({pct / 100})"></span></span>
        {#if eta}<span class="faint">{eta}</span>{/if}
      </span>
    {:else if working && p.finished}
      <span class="done" use:tip={summary} data-t="progress"><Icon name="check" size={12} draw /> {t('{phase} finished', { phase: t(phases[p.phase]) })}</span>
    {/if}
  </div>

  {#if open && app.view.length}
    <span class="pos" data-t="meta">{app.fi + 1} / {app.view.length}{#if app.current}<span class="faint nm">{app.current.name}</span>{/if}</span>
  {/if}

  {#if open}
    <div class="right">
      <label class="sort">{t('Sort')}
        <select bind:value={app.sort} aria-label={t('Sort by')} data-t="sort">
          {#each SORTS as s (s.key)}<option value={s.key}>{t(s.name)}</option>{/each}
        </select></label>
      <button class="sw" aria-pressed={app.groupedEff} onclick={() => (app.grouped = !app.grouped)}
        use:tip={{ text: t('Collapse burst series'), key: 'G' }} data-t="series-toggle">
        <span class="track"><span class="knob"></span></span>{t('Series')}</button>
      <button class="sw" aria-pressed={app.autoAdvance} onclick={() => app.setPref('autoAdvance', !app.autoAdvance)}
        use:tip={t('After rating a photo, move to the next one')} data-t="advance-toggle">
        <span class="track"><span class="knob"></span></span>{t('Auto-advance')}</button>
      <span class="size">
        <button class="ghost tiny" onclick={() => app.thumbStep(-1)} disabled={app.thumb <= THUMB.min} aria-label={t('Smaller thumbnails')} use:tip={{ text: t('Smaller thumbnails'), key: '-' }}><Icon name="minus" size={12} /></button>
        <input type="range" min={THUMB.min} max={THUMB.max} step="10" value={app.thumb} oninput={(e) => app.setPref('thumb', e.currentTarget.value)}
          aria-label={t('Thumbnail size')} data-t="thumb-size" />
        <button class="ghost tiny" onclick={() => app.thumbStep(1)} disabled={app.thumb >= THUMB.max} aria-label={t('Larger thumbnails')} use:tip={{ text: t('Larger thumbnails'), key: '=' }}><Icon name="plus" size={12} /></button>
      </span>
    </div>
  {/if}
</footer>

<style>
  .status { height: var(--status-h); flex: none; display: flex; align-items: center; gap: 16px; padding: 0 8px 0 12px; background: var(--bg-raised);
    border-top: 1px solid var(--line); font-size: 12px; color: var(--text-dim); white-space: nowrap; }
  .left { flex: 1; min-width: 0; display: flex; align-items: center; overflow: hidden; }
  .faint { color: var(--text-faint); }
  .setup { color: var(--warn); overflow: hidden; text-overflow: ellipsis; }
  .job { display: inline-flex; align-items: center; gap: 8px; }
  .job b { font-weight: 600; color: var(--text); }
  .spin { width: 10px; height: 10px; border-radius: 50%; border: 2px solid var(--bg-active); border-top-color: var(--accent); animation: spin var(--t-spin) linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .mini { width: 90px; height: 4px; border-radius: 2px; background: var(--bg-sunken); overflow: hidden; box-shadow: inset 0 0 0 1px var(--line); }
  .mini span { display: block; height: 100%; background: var(--accent); transform-origin: left; transition: transform var(--t-med) var(--ease-out); }
  .done { display: inline-flex; align-items: center; gap: 6px; color: var(--text-dim); animation: done-in var(--t-slow) var(--ease-out); }
  .done :global(svg) { color: var(--ok); }
  @keyframes done-in { from { opacity: 0; transform: translateY(3px); } }
  .pos { color: var(--text); display: inline-flex; gap: 8px; max-width: 30vw; }
  .nm { overflow: hidden; text-overflow: ellipsis; }
  .right { display: flex; align-items: center; gap: 14px; }
  .sort { display: inline-flex; align-items: center; gap: 6px; }
  .sort select { padding: 1px 4px; font-size: 12px; height: 22px; }

  /* small switches: the knob slides, the track takes the amber */
  .sw { border: 0; background: transparent; padding: 2px 2px; gap: 6px; color: var(--text-dim); font-size: 12px; }
  .sw:hover:not(:disabled) { background: transparent; color: var(--text); }
  .sw:active:not(:disabled) { transform: none; }
  .track { width: 24px; height: 14px; border-radius: 7px; background: var(--bg-active); box-shadow: inset 0 0 0 1px var(--line-strong); position: relative; flex: none;
    transition: background-color var(--t-fast) var(--ease-std); }
  .knob { position: absolute; top: 2px; left: 2px; width: 10px; height: 10px; border-radius: 50%; background: var(--text-dim);
    transition: transform var(--t-med) var(--ease-spring), background-color var(--t-fast); }
  .sw[aria-pressed="true"] { color: var(--text); }
  .sw[aria-pressed="true"] .track { background: var(--accent); box-shadow: none; }
  .sw[aria-pressed="true"] .knob { transform: translateX(10px); background: var(--accent-ink); }
  .sw:active:not(:disabled) .knob { width: 12px; }

  .size { display: inline-flex; align-items: center; gap: 2px; }
  .size input { width: 90px; padding: 0; border: 0; background: transparent; }
  @media (max-width: 1180px) { .nm { display: none; } .size input { width: 60px; } .right { gap: 10px; } }
  .tiny { padding: 3px; }
</style>
