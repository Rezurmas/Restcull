<script>
  // The bar at the top: the filter panel switch, the folder menu, grid / large view, undo, and the commands that act on a
  // whole folder. Path entry lives on the start screen and in the folder menu (Add a folder…), not here.
  import { app } from '../lib/app.svelte.js';
  import { tip } from '../lib/tip.js';
  import { rise, riseOut } from '../lib/motion.js';
  import { t, plural } from '../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  let { busy = false, onloupe } = $props();
  const name = (p) => p.split(/[\\/]/).filter(Boolean).pop() || p;
  const dir = $derived(app.dirs.find((d) => d.id === app.dirId) ?? null);
  const open = $derived(app.dirId !== null);

  let menuOpen = $state(false);
  let menuEl = $state();
  let btnEl = $state();

  function addFolder() {
    menuOpen = false;
    app.browse = { start: dir?.path ?? '', onPick: (p) => app.startScan(p) };
  }
  function rescan() {
    menuOpen = false;
    if (dir) app.startScan(dir.path);
  }
  function pick(id) {
    menuOpen = false;
    if (id !== app.dirId) app.loadPhotos(id);
  }

  // the folder menu: closes on a click outside or Escape; arrows move between its items
  $effect(() => {
    if (!menuOpen) return;
    const items = () => [...menuEl.querySelectorAll('[role^=menuitem]:not(:disabled)')];
    (menuEl.querySelector('[aria-checked=true]') ?? items()[0])?.focus();
    const down = (e) => { if (!menuEl.contains(e.target) && !btnEl.contains(e.target)) menuOpen = false; };
    const key = (e) => {
      if (e.key === 'Escape') { e.stopPropagation(); e.preventDefault(); menuOpen = false; btnEl.focus(); return; }
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        const list = items();
        const i = list.indexOf(document.activeElement);
        list[(i + (e.key === 'ArrowDown' ? 1 : -1) + list.length) % list.length]?.focus();
        e.preventDefault();
        e.stopPropagation();
      }
    };
    addEventListener('pointerdown', down, true);
    addEventListener('keydown', key, true);
    return () => { removeEventListener('pointerdown', down, true); removeEventListener('keydown', key, true); };
  });
</script>

<header class="top" data-t="topbar">
  {#if open}
    <button class="ghost icon" class:on={app.sidebar} aria-pressed={app.sidebar} aria-label={t('Filter panel')}
      use:tip={{ text: t('Filter panel'), key: 'Ctrl+B' }} onclick={() => app.setPref('sidebar', !app.sidebar)} data-t="sidebar-toggle">
      <Icon name="sidebar" size={16} /></button>
  {/if}
  <span class="brand">Restcull</span>

  <div class="folder">
    {#if app.dirs.length}
      <button class="ghost fbtn" bind:this={btnEl} aria-haspopup="menu" aria-expanded={menuOpen} onclick={() => (menuOpen = !menuOpen)}
        use:tip={dir ? dir.path : ''} data-t="folder-menu">
        <Icon name="folder" /> <span class="fname">{dir ? name(dir.path) : t('Choose a folder')}</span>
        <span class="chev" class:up={menuOpen}><Icon name="down" size={12} /></span></button>
    {/if}
    {#if menuOpen}
      <div class="menu" role="menu" bind:this={menuEl} in:rise={{ y: -4, duration: 120 }} out:riseOut={{ y: -4, duration: 100 }} aria-label={t('Scanned folders')}>
        {#each [...app.dirs].reverse() as d (d.id)}
          <button role="menuitemradio" class="mi" aria-checked={d.id === app.dirId} onclick={() => pick(d.id)} title={d.path}>
            <span class="tick">{#if d.id === app.dirId}<Icon name="check" size={12} />{/if}</span>
            <span class="mname">{name(d.path)}</span>
            <span class="mcount">{d.photos}</span></button>
        {/each}
        <hr />
        {#if dir}<button role="menuitem" class="mi" disabled={busy} onclick={rescan}><span class="tick"><Icon name="refresh" size={12} spin={busy} /></span>{t('Scan this folder again')}</button>{/if}
        <button role="menuitem" class="mi" onclick={addFolder} data-t="add-folder"><span class="tick"><Icon name="plus" size={12} /></span>{t('Add a folder…')}</button>
      </div>
    {/if}
  </div>

  {#if open}
    <div class="seg view" role="radiogroup" aria-label={t('View')}>
      <span class="thumbpos" class:right={app.loupe}></span>
      <button role="radio" aria-checked={!app.loupe} class:on={!app.loupe} onclick={() => (app.loupe = false)} use:tip={{ text: t('Grid'), key: 'Esc' }}>
        <Icon name="grid" /> <span class="lbl">{t('Grid')}</span></button>
      <button role="radio" aria-checked={app.loupe} class:on={app.loupe} disabled={!app.view.length} onclick={() => !app.loupe && onloupe?.()} use:tip={{ text: t('Large view'), key: 'Enter' }} data-t="view-loupe">
        <Icon name="loupe" /> <span class="lbl">{t('Large view')}</span></button>
    </div>
  {/if}

  {#if app.error}<span class="err" in:rise={{ y: -2, duration: 200 }} use:tip={app.error}>{app.error}</span>{/if}
  <span class="spacer"></span>

  {#if open}
    <button class="ghost icon" disabled={!app.canUndo} onclick={() => app.undo()} aria-label={t('Undo')} use:tip={{ text: t('Undo'), key: 'Ctrl+Z' }}><Icon name="undo" size={16} /></button>
    <button class="ghost icon" disabled={!app.canRedo} onclick={() => app.redo()} aria-label={t('Redo')} use:tip={{ text: t('Redo'), key: 'Ctrl+Shift+Z' }}><Icon name="redo" size={16} /></button>
    <span class="sep"></span>
    <button data-t="suggest" onclick={() => (app.suggestOpen = true)} use:tip={t('Sort undecided photos by the flags')}><Icon name="sparkle" /> <span class="lbl">{t('Suggestions…')}</span></button>
    <button data-t="export" onclick={() => (app.exportOpen = true)} use:tip={t('Move rejected / copy the best')}><Icon name="export" /> <span class="lbl">{t('Export…')}</span></button>
    <span class="sep"></span>
  {/if}
  <button class="ghost icon" aria-label={t('Settings')} use:tip={{ text: t('Settings'), key: 'Ctrl+,' }} onclick={() => (app.settingsOpen = true)} data-t="settings"><Icon name="gear" size={16} /></button>
  <button class="ghost icon" class:on={app.helpOpen} aria-pressed={app.helpOpen} aria-label={t('Help')} use:tip={{ text: t('Shortcuts and quick guide'), key: '?' }}
    onclick={() => (app.helpOpen = !app.helpOpen)} data-t="help"><Icon name="help" size={16} /></button>
</header>

<style>
  .top { height: var(--bar-h); flex: none; display: flex; align-items: center; gap: 8px; padding: 0 10px 0 8px; background: var(--bg-raised);
    border-bottom: 1px solid var(--line); position: relative; z-index: 12; }
  .brand { font-family: var(--font-display); font-weight: 600; font-size: 15px; letter-spacing: 0.005em; margin: 0 4px 0 2px; color: var(--text); }
  .icon { padding: 6px; }
  .icon.on { color: var(--text); background: var(--bg-active); }
  .sep { width: 1px; height: 20px; background: var(--line); margin: 0 2px; }
  .spacer { flex: 1; }
  .err { color: var(--bad); max-width: 36ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .folder { position: relative; }
  .fbtn { color: var(--text); font-weight: 600; padding: 5px 8px; max-width: 280px; }
  .fname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chev { display: inline-flex; color: var(--text-faint); transition: transform var(--t-fast) var(--ease-std); }
  .chev.up { transform: rotate(180deg); }
  .menu { position: absolute; top: calc(100% + 6px); left: 0; min-width: 260px; max-width: 420px; max-height: 60vh; overflow: auto; padding: 4px;
    background: var(--bg-panel); border: 1px solid var(--line-strong); border-radius: var(--r-lg); box-shadow: var(--shadow-pop);
    transform-origin: top left; }
  .mi { width: 100%; border: 0; background: transparent; border-radius: var(--r-sm); padding: 6px 8px; justify-content: flex-start; gap: 8px; text-align: left; }
  .mi:hover:not(:disabled), .mi:focus-visible { background: var(--bg-hover); outline: none; }
  .mi:active:not(:disabled) { transform: none; }
  .tick { width: 14px; display: inline-flex; color: var(--accent); flex: none; }
  .mname { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mcount { color: var(--text-faint); }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }

  /* the segmented switch: one raised thumb slides under the chosen option */
  .seg { position: relative; display: inline-grid; grid-auto-flow: column; grid-auto-columns: 1fr; padding: 2px; border-radius: var(--r-md);
    background: var(--bg-sunken); border: 1px solid var(--line); margin-left: 6px; }
  .seg button { position: relative; z-index: 1; border: 0; background: transparent; color: var(--text-dim); padding: 3px 12px; justify-content: center; }
  .seg button:hover:not(:disabled) { background: transparent; color: var(--text); }
  .seg button.on { color: var(--text); }
  .thumbpos { position: absolute; top: 2px; bottom: 2px; left: 2px; width: calc(50% - 2px); border-radius: 4px; background: var(--bg-active);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.35); transition: transform var(--t-med) var(--ease-std); }
  .thumbpos.right { transform: translateX(100%); }
  /* a narrow window keeps the icons and drops the words (the tooltips still name them) */
  @media (max-width: 1020px) { .lbl { display: none; } .seg button { padding: 3px 9px; } .fbtn { max-width: 160px; } }
</style>
