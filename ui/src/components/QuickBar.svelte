<script>
  // Above the grid: the decision filter used most (a segmented switch), the selection, and file name search.
  // The rest of the filters is in the panel on the left.
  import { tick } from 'svelte';
  import { fade } from 'svelte/transition';
  import { app } from '../lib/app.svelte.js';
  import { fdur } from '../lib/motion.js';
  import { tip } from '../lib/tip.js';
  import { t, i18n } from '../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  const f = $derived(app.filter);
  const c = $derived(app.stats);
  const STATUS = [
    { key: 'all', name: 'All', n: () => c.all },
    { key: 'unrated', name: 'Undecided', n: () => c.unrated },
    { key: 'rated', name: 'Rated', n: () => c.rated },
    { key: 'picked', name: 'Picked', n: () => c.picked },
    { key: 'rejected', name: 'Rejected', n: () => c.rejected },
  ];

  let btns = $state([]);
  let pos = $state({ x: 0, w: 0, base: 0, ready: false });
  // the raised thumb follows the chosen option; widths change with the language and the counts. It is as wide as the widest
  // option and stretched to the chosen one with scaleX (compositor-only; the corners stay round because the factor is near 1)
  $effect(() => {
    const i = STATUS.findIndex((s) => s.key === f.status);
    void i18n.lang; void c.all; void c.unrated; void c.rated; void c.picked; void c.rejected;
    tick().then(() => {
      const b = btns[i];
      if (b) pos = { x: b.offsetLeft, w: b.offsetWidth, base: Math.max(...btns.map((x) => x?.offsetWidth ?? 0)), ready: true };
    });
  });
</script>

<div class="qbar" data-t="filterbar">
  <div class="seg" role="radiogroup" aria-label={t('Show')}>
    <span class="thumbpos" class:ready={pos.ready} style="width: {pos.base}px; transform: translateX({pos.x - 2}px) scaleX({pos.base ? pos.w / pos.base : 1})"></span>
    {#each STATUS as s, i (s.key)}
      <button bind:this={btns[i]} role="radio" aria-checked={f.status === s.key} class:on={f.status === s.key} onclick={() => (f.status = s.key)} data-t={'st-' + s.key}>
        {t(s.name)} <span class="n">{s.n()}</span></button>
    {/each}
  </div>

  {#if app.sel.size > 1}
    <span class="selinfo" transition:fade={{ duration: fdur(120) }} data-t="selinfo">
      <Icon name="check" size={12} draw /> {app.sel.size} {t('selected')}
      <button class="ghost" onclick={() => app.clearSelection()} use:tip={{ text: t('Clear the selection'), key: 'Esc' }}>{t('clear')}</button></span>
  {/if}
  {#if app.filtered && !app.sidebar}
    <span class="count" transition:fade={{ duration: fdur(120) }} data-t="count">{t('Showing {a} of {b}', { a: app.view.length, b: app.items.length })}
      <button class="ghost" onclick={() => app.resetFilter()}>{t('Clear filters')}</button></span>
  {/if}

  <span class="spacer"></span>

  <label class="search" class:has={f.q}>
    <Icon name="search" />
    <input type="search" placeholder={t('Search file names')} bind:value={app.filter.q} aria-label={t('Search by file name')} data-t="search" />
  </label>
</div>

<style>
  .qbar { flex: none; display: flex; align-items: center; gap: 12px; padding: 6px 12px; min-height: 40px; box-sizing: border-box;
    border-bottom: 1px solid var(--line); background: var(--bg); }
  .seg { position: relative; display: inline-flex; padding: 2px; border-radius: var(--r-md); background: var(--bg-sunken); border: 1px solid var(--line); }
  .seg button { position: relative; z-index: 1; border: 0; background: transparent; color: var(--text-dim); padding: 3px 11px; }
  .seg button:hover:not(:disabled) { background: transparent; color: var(--text); }
  .seg button.on { color: var(--text); }
  .n { color: var(--text-faint); font-size: 12px; }
  .seg button.on .n { color: var(--text-dim); }
  .thumbpos { position: absolute; top: 2px; bottom: 2px; left: 2px; transform-origin: 0 0; border-radius: 4px; background: var(--bg-active); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.35); }
  .thumbpos.ready { transition: transform var(--t-med) var(--ease-std); }

  .selinfo { display: inline-flex; align-items: center; gap: 6px; color: var(--accent); }
  .count { color: var(--text-dim); display: inline-flex; align-items: center; gap: 6px; }
  .selinfo button, .count button { padding: 1px 8px; font-size: 12px; }
  .spacer { flex: 1; }

  .search { display: inline-flex; align-items: center; gap: 6px; padding: 0 8px; height: 28px; border-radius: var(--r-md); color: var(--text-faint);
    background: var(--bg-sunken); border: 1px solid var(--line-strong); transition: border-color var(--t-instant), box-shadow var(--t-fast); }
  .search:hover { border-color: #555555; }
  .search:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); color: var(--text-dim); }
  .search.has { color: var(--accent); }
  .search input { border: 0; background: transparent; padding: 0; width: 180px; } /* a fixed width: growing on focus would re-lay out the bar */
</style>
