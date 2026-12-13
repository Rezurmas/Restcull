<script>
  // Right click on a tile: the marks and views for that photo (or for the selection it belongs to), each with its key, so the
  // menu also teaches the shortcuts. Opens at once, without animation: it answers a click that already happened.
  import { app } from '../lib/app.svelte.js';
  import { LABELS, LABEL_COLORS } from '../lib/filter.js';
  import { t, plural } from '../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  let { onloupe } = $props();
  let el = $state();
  let pos = $state({ x: app.menu.x, y: app.menu.y });
  let hover = $state(0);
  const targets = $derived(app.targets());
  const one = $derived(targets.length === 1 ? targets[0] : null);
  const inSeries = $derived(!!app.curCard && app.curCard.n > 1);

  const close = () => (app.menu = null);
  const run = (fn) => () => { close(); fn(); };

  $effect(() => {
    // keep the menu inside the window
    const r = el.getBoundingClientRect();
    pos = { x: Math.min(app.menu.x, innerWidth - r.width - 6), y: Math.min(app.menu.y, innerHeight - r.height - 6) };
    el.querySelector('[role=menuitem]')?.focus();
    const down = (e) => { if (!el.contains(e.target)) close(); };
    const key = (e) => {
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); return; }
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        const items = [...el.querySelectorAll('[role=menuitem]:not(:disabled)')];
        const i = items.indexOf(document.activeElement);
        items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length]?.focus();
        e.preventDefault();
        e.stopPropagation();
      }
    };
    addEventListener('pointerdown', down, true);
    addEventListener('keydown', key, true);
    addEventListener('blur', close);
    addEventListener('resize', close);
    return () => {
      removeEventListener('pointerdown', down, true);
      removeEventListener('keydown', key, true);
      removeEventListener('blur', close);
      removeEventListener('resize', close);
    };
  });
</script>

<div class="cm" role="menu" tabindex="-1" bind:this={el} style="left:{pos.x}px; top:{pos.y}px" oncontextmenu={(e) => e.preventDefault()} data-t="context-menu">
  <p class="head">{one ? one.name : t('{n} selected photos', { n: targets.length })}</p>
  <div class="row stars" role="group" aria-label={t('Rating')} onpointerleave={() => (hover = 0)}>
    {#each [1, 2, 3, 4, 5] as n}
      <button role="menuitem" class="st" class:lit={(hover || (one?.rating > 0 ? one.rating : 0)) >= n} onpointerenter={() => (hover = n)}
        onclick={run(() => app.rate(n))} aria-label={t(plural(n, '{n} star', '{n} stars (2-4)', '{n} stars'), { n })}>★</button>
    {/each}
    <kbd>1–5</kbd>
  </div>
  <button role="menuitem" class="mi" onclick={run(() => app.togglePick())}><span class="ic ok"><Icon name="flag" fill={!!one?.pick} /></span>{one?.pick ? t('Remove the pick') : t('Pick')}<kbd>P</kbd></button>
  <button role="menuitem" class="mi" onclick={run(() => app.rate(-1))}><span class="ic bad"><Icon name="x" /></span>{t('Reject')}<kbd>X</kbd></button>
  <button role="menuitem" class="mi" onclick={run(() => app.unflag())}><span class="ic"></span>{t('Remove pick and reject')}<kbd>U</kbd></button>
  <div class="row labels" role="group" aria-label={t('Colour labels')}>
    {#each LABELS as l (l)}
      <button role="menuitem" class="dot" class:on={one?.label === l} style="--c:{LABEL_COLORS[l]}" onclick={run(() => app.setLabel(l))} aria-label={t(l)} title={t(l)}></button>
    {/each}
    <kbd>6–9</kbd>
  </div>
  <hr />
  {#if one}
    <button role="menuitem" class="mi" onclick={run(() => onloupe?.())}><span class="ic"><Icon name="loupe" /></span>{t('Open in the large view')}<kbd>Enter</kbd></button>
    <button role="menuitem" class="mi" onclick={run(() => { app.togglePin(); })}><span class="ic"><Icon name="compare" /></span>{app.pins.includes(one.id) ? t('Unpin') : t('Pin to compare')}<kbd>C</kbd></button>
    {#if inSeries}
      <button role="menuitem" class="mi" onclick={run(() => app.chooseInSeries())}><span class="ic"><Icon name="stack" /></span>{t('Keep this frame, reject the rest of the series')}<kbd>S</kbd></button>
    {/if}
  {/if}
  <button role="menuitem" class="mi" onclick={run(() => app.selectAll())}><span class="ic"></span>{t('Select all shown')}<kbd>Ctrl+A</kbd></button>
</div>

<style>
  .cm { position: fixed; z-index: 60; min-width: 250px; max-width: 340px; padding: 4px; background: var(--bg-panel); border: 1px solid var(--line-strong);
    border-radius: var(--r-lg); box-shadow: var(--shadow-pop); }
  .head { margin: 0; padding: 6px 10px 4px; color: var(--text-faint); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mi { width: 100%; border: 0; background: transparent; border-radius: var(--r-sm); padding: 5px 8px; justify-content: flex-start; gap: 8px; text-align: left; }
  .mi:hover:not(:disabled), .mi:focus-visible, .row button:focus-visible { background: var(--bg-hover); outline: none; }
  .mi:active:not(:disabled) { transform: none; background: var(--bg-active); }
  .mi kbd, .row kbd { margin-left: auto; }
  .ic { width: 16px; display: inline-flex; justify-content: center; color: var(--text-dim); flex: none; }
  .ic.ok { color: var(--ok); } .ic.bad { color: var(--bad); }
  .row { display: flex; align-items: center; gap: 2px; padding: 3px 8px; }
  .st { border: 0; background: transparent; padding: 0 3px; font-size: 18px; line-height: 1.2; color: var(--line-strong); border-radius: var(--r-sm); }
  .st:hover:not(:disabled) { background: transparent; }
  .st.lit { color: var(--star); }
  .labels { gap: 8px; padding: 6px 10px; }
  .dot { width: 14px; height: 14px; padding: 0; border-radius: 50%; background: var(--c); border: 2px solid transparent; opacity: 0.75; }
  .dot:hover:not(:disabled) { background: var(--c); opacity: 1; transform: scale(1.15); }
  .dot.on { opacity: 1; border-color: var(--text); }
  hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
</style>
