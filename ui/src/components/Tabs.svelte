<script>
  // Tabs (WAI-ARIA tab pattern): arrows, Home and End move between tabs; an underline slides to the chosen one.
  import { tick } from 'svelte';
  import { i18n } from '../lib/i18n.svelte.js';
  import { byKey } from '../lib/motion.js';

  let { tabs, active = $bindable(), id = 'tabs' } = $props();
  let btns = $state([]);
  let line = $state({ x: 0, w: 0, ready: false });
  let snap = $state(false); // the tab was changed with the keys: the underline jumps

  $effect(() => {
    const i = tabs.findIndex((x) => x.key === active);
    void i18n.lang;
    tick().then(() => {
      const b = btns[i];
      if (b) { snap = byKey(); line = { x: b.offsetLeft, w: b.offsetWidth, ready: line.ready || line.w > 0 }; }
    });
  });

  function key(e, i) {
    const n = tabs.length;
    let j = null;
    if (e.key === 'ArrowRight') j = (i + 1) % n;
    else if (e.key === 'ArrowLeft') j = (i - 1 + n) % n;
    else if (e.key === 'Home') j = 0;
    else if (e.key === 'End') j = n - 1;
    if (j === null) return;
    e.preventDefault();
    e.stopPropagation();
    active = tabs[j].key;
    btns[j]?.focus();
  }
</script>

<div class="tabs" role="tablist">
  {#each tabs as tb, i (tb.key)}
    <button bind:this={btns[i]} role="tab" id="{id}-t-{tb.key}" aria-selected={active === tb.key} aria-controls="{id}-p-{tb.key}"
      tabindex={active === tb.key ? 0 : -1} class:on={active === tb.key} onclick={() => (active = tb.key)} onkeydown={(e) => key(e, i)}
      data-t={'tab-' + tb.key}>{tb.label}</button>
  {/each}
  <span class="line" class:ready={line.ready && !snap} style="transform: translateX({line.x}px) scaleX({line.w})"></span>
</div>

<style>
  .tabs { position: relative; display: flex; gap: 4px; border-bottom: 1px solid var(--line); margin: 0 -22px; padding: 0 14px; }
  button { border: 0; background: transparent; color: var(--text-dim); padding: 8px 10px 9px; border-radius: var(--r-sm) var(--r-sm) 0 0; }
  button:hover:not(:disabled) { background: transparent; color: var(--text); }
  button:active:not(:disabled) { transform: none; }
  button.on { color: var(--text); }
  /* 1 px wide, stretched to the tab with scaleX: the slide is compositor-only */
  .line { position: absolute; left: 0; bottom: -1px; height: 2px; width: 1px; transform-origin: 0 0; background: var(--accent); }
  .line.ready { transition: transform var(--t-med) var(--ease-std); }
</style>
