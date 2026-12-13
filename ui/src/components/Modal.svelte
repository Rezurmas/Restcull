<script>
  import { fade } from 'svelte/transition';
  import { kfdur, pop, popOut } from '../lib/motion.js';
  import { t } from '../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  let { title, onclose, wide = false, width = 0, front = false, children } = $props();
  let box;
  let downOnOverlay = false;
  const uid = 'dlg-' + Math.random().toString(36).slice(2, 8);
  // keep Tab inside the dialog
  function trap(e) {
    if (e.key !== 'Tab') return;
    const f = [...box.querySelectorAll('button, input, select, textarea, a[href], [tabindex]:not([tabindex="-1"])')].filter((x) => !x.disabled && x.offsetParent !== null);
    if (!f.length) { e.preventDefault(); return; }
    const first = f[0], last = f[f.length - 1];
    if (e.shiftKey && (document.activeElement === first || document.activeElement === box)) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  }
  // move keyboard focus into the dialog (and give it back on close)
  $effect(() => {
    const prev = document.activeElement;
    (box.querySelector('[autofocus], input, select, button:not(.x)') ?? box).focus();
    return () => prev instanceof HTMLElement && prev.focus();
  });
</script>

<div class="overlay" class:front transition:fade={{ duration: kfdur(140) }} onmousedown={(e) => (downOnOverlay = e.target === e.currentTarget)} onclick={(e) => e.target === e.currentTarget && downOnOverlay && onclose()} role="presentation">
  <div class="dlg" class:wide style={width ? `width: min(${width}px, 94vw)` : undefined} bind:this={box} tabindex="-1" in:pop out:popOut role="dialog" aria-modal="true" aria-labelledby={uid} onkeydown={trap}>
    <button class="x ghost" onclick={onclose} aria-label={t('Close')}><Icon name="close" size={14} /></button>
    <h3 id={uid}>{title}</h3>
    {@render children()}
  </div>
</div>

<style>
  .overlay { position: fixed; inset: 0; z-index: 30; background: rgba(0, 0, 0, 0.5); backdrop-filter: blur(2px); display: grid; place-items: center; }
  .overlay.front { z-index: 40; }
  .dlg { position: relative; background: var(--bg-panel); border: 1px solid var(--line-strong); border-radius: var(--r-lg); box-shadow: var(--shadow-pop);
    padding: 18px 22px 20px; width: min(440px, 92vw); max-height: 86vh; overflow: auto; display: flex; flex-direction: column; gap: 10px; outline: none; }
  .dlg.wide { width: min(860px, 94vw); }
  h3 { margin: 0 28px 2px 0; font-family: var(--font-display); font-size: 18px; font-weight: 600; }
  .x { position: absolute; right: 12px; top: 14px; padding: 5px; }
  .dlg :global(p) { margin: 0; }
  .dlg :global(.hint) { color: var(--text-faint); font-size: 12px; }
  .dlg :global(.ok) { color: var(--ok); }
  .dlg :global(.err) { color: var(--bad); }
  .dlg :global(hr) { width: 100%; border: 0; border-top: 1px solid var(--line); margin: 4px 0; }
</style>
