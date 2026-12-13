<script>
  // The shell: wires the components to the shared state (lib/app.svelte.js), the server events and the keyboard.
  import './lib/theme.css';
  import { onMount } from 'svelte';
  import { fly } from 'svelte/transition';
  import { flip } from 'svelte/animate';
  import { app } from './lib/app.svelte.js';
  import { actionForKey } from './lib/keys.js';
  import { nextZoomTrack } from './grid.js';
  import { dur, setReducedMotion } from './lib/motion.js';
  import Icon from './components/Icon.svelte';
  import TopBar from './components/TopBar.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import QuickBar from './components/QuickBar.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import Settings from './components/Settings.svelte';
  import ContextMenu from './components/ContextMenu.svelte';
  import Grid from './components/Grid.svelte';
  import Loupe from './components/Loupe.svelte';
  import Welcome from './components/Welcome.svelte';
  import { t, plural } from './lib/i18n.svelte.js';
  import HelpPanel from './components/HelpPanel.svelte';
  import BrowseDialog from './components/BrowseDialog.svelte';
  import ExportDialog from './components/ExportDialog.svelte';
  import SuggestDialog from './components/SuggestDialog.svelte';

  let grid = $state();

  const PHASES = { scan: 'Scanning', thumbs: 'Thumbnails', series: 'Series', analyze: 'Face analysis', rank: 'Ranking' }; // translated where shown
  const p = $derived(app.progress);
  const working = $derived(!!p && p.phase in PHASES);
  const busy = $derived(working && !p.finished);
  const open = $derived(app.dirId !== null);

  // view preferences that live on the document: the surround behind the large view and reduced motion
  $effect(() => {
    const root = document.documentElement;
    root.dataset.surround = app.surround;
    root.classList.toggle('reduce-motion', app.reduceMotion);
    setReducedMotion(app.reduceMotion);
  });

  const MARKS = new Set(['rate', 'label', 'pick', 'unflag', 'chooseInSeries', 'undo', 'redo', 'compare', 'loupe', 'toggleGroup', 'faceZoom', 'boxes', 'compo', 'zoom100', 'inspector']);
  const inField = (t) => t instanceof HTMLInputElement || t instanceof HTMLSelectElement || t instanceof HTMLTextAreaElement || t?.isContentEditable;

  // the 100 % view and the inspector belong to the open loupe: they do not wait behind a closed one
  $effect(() => { if (!app.loupe) { app.zoom100 = false; app.inspector = false; } });

  function openLoupe() {
    if (app.current) grid?.openLoupe(app.current.id);
    else app.loupe = true;
  }

  function escape() {
    if (app.menu) app.menu = null;
    else if (app.helpOpen) app.helpOpen = false; // the help panel is on top of everything
    else if (app.zoom100) app.zoom100 = false;
    else if (app.inspector) app.inspector = false;
    else if (app.loupe && app.pins.length) app.pins = [];
    else if (app.loupe) app.loupe = false;
    else if (app.sel.size) app.clearSelection();
    else if (app.pins.length) app.pins = [];
  }

  function onKey(e) {
    const a = actionForKey(e);
    if (!a) return;
    // a dialog closes on the first Escape, also when one of its fields has focus
    if (a.type === 'escape' && (app.browse || app.exportOpen || app.suggestOpen || app.settingsOpen)) {
      if (app.browse) app.browse = null; else { app.exportOpen = false; app.suggestOpen = false; app.settingsOpen = false; }
      return;
    }
    if (a.type === 'settings') { e.preventDefault(); if (!app.browse && !app.exportOpen && !app.suggestOpen) app.settingsOpen = !app.settingsOpen; return; }
    if (inField(e.target)) {
      if (a.type === 'escape') e.target.blur();
      return;
    }
    // Enter and Space on a focused button (a toast's Undo, a filter chip) belong to that button
    if (a.type === 'loupe' && e.target instanceof Element && e.target.closest('button, a, summary, [role=button], [role=radio]')) return;
    // an open dialog takes only Escape (its own buttons and fields do the rest)
    if (app.browse) { if (a.type === 'escape') app.browse = null; return; }
    if (app.exportOpen || app.suggestOpen || app.settingsOpen) {
      if (a.type === 'escape') { app.exportOpen = false; app.suggestOpen = false; app.settingsOpen = false; }
      return;
    }
    if (app.menu) return; // the right-click menu has its own keys
    if (a.type === 'help') { if (!e.repeat) app.helpOpen = !app.helpOpen; return; }
    // the help panel takes only Escape: no rating or moving the photo underneath
    if (app.helpOpen) { if (a.type === 'escape') app.helpOpen = false; return; }
    // a held key repeats moves, not marks (each mark is a request and an undo step)
    if (e.repeat && MARKS.has(a.type)) { e.preventDefault(); return; }
    if (a.type === 'sidebar') { e.preventDefault(); if (open) app.setPref('sidebar', !app.sidebar); return; }
    if (a.type === 'thumb') { e.preventDefault(); if (open && !app.loupe) app.thumbStep(a.dir); return; }
    if (!app.view.length) { if (a.type === 'escape') escape(); return; }

    switch (a.type) {
      case 'rate': app.rate(a.value); break;
      case 'label': app.setLabel(a.value); break;
      case 'pick': app.togglePick(); break;
      case 'unflag': app.unflag(); break;
      case 'chooseInSeries': app.chooseInSeries(); break;
      case 'undo': app.undo(); break;
      case 'redo': app.redo(); break;
      case 'selectAll': app.selectAll(); break;
      case 'toggleGroup': app.grouped = !app.grouped; break;
      case 'series': app.seriesStep(a.dir); break;
      case 'compare': {
        if (app.togglePin()) app.notify(t('Pinned {name}: move to another photo to compare (C again unpins, up to 4 side by side)', { name: app.current.name }));
        break;
      }
      case 'faceZoom': {
        const id = app.current?.id;
        if (!app.loupe) openLoupe();
        app.ensureFaces(id).then(() => { app.zoomTrack = nextZoomTrack(app.faces[id]?.faces ?? [], app.zoomTrack); });
        break;
      }
      case 'boxes': app.showBoxes = !app.showBoxes; break;
      case 'compo':
        if (!app.loupe) openLoupe();
        app.setPref('showCompo', !app.showCompo);
        break;
      case 'zoom100':
        if (!app.loupe) openLoupe();
        app.zoom100 = !app.zoom100;
        break;
      case 'inspector':
        if (!app.loupe) openLoupe();
        app.inspector = !app.inspector;
        break;
      case 'loupe': if (app.loupe) app.loupe = false; else openLoupe(); break;
      case 'escape': escape(); break;
      case 'move': app.move(a.key, a.extend); break;
      case 'jump': app.jump(a.end, a.extend); break;
      default: return; // not handled here: let the browser have the key
    }
    e.preventDefault();
  }

  onMount(() => {
    (async () => {
      await app.refreshState();
      if (app.dirs.length && app.dirId === null) await app.loadPhotos(app.dirs[app.dirs.length - 1].id);
    })();
    const es = new EventSource('/api/events');
    es.onmessage = async (ev) => {
      let msg;
      try { msg = JSON.parse(ev.data); } catch { return; } // a broken event: the next one carries the state
      app.progress = msg;
      if (msg.finished) {
        await app.refreshState();
        // a later phase of a folder the user has left must not pull them back; a finished scan may show a newly added folder
        if (msg.dir_id && (app.dirId === null || msg.dir_id === app.dirId || msg.phase === 'scan')) await app.loadPhotos(msg.dir_id);
        if (msg.imported && msg.phase === 'scan') app.notify(t('Took ratings and labels of {n} {photos} from existing .xmp files', { n: msg.imported, photos: plural(msg.imported, t('photo'), t('photos (2-4)'), t('photos')) }));
      }
    };
    const setupTimer = setInterval(() => { if (app.setupMsg) app.refreshState(); }, 3000);
    return () => { es.close(); clearInterval(setupTimer); };
  });
</script>

<svelte:window onkeydown={onKey} />

<TopBar {busy} onloupe={openLoupe} />
<div class="main">
  {#if open && app.sidebar}<Sidebar />{/if}
  <div class="content">
    {#if open}<QuickBar />{/if}
    {#if open || app.items.length}
      <Grid bind:this={grid} />
    {:else}
      <Welcome {busy} />
    {/if}
  </div>
</div>
{#if open || working || app.setupMsg}<StatusBar {working} {busy} phases={PHASES} />{/if}

{#if app.loupe && app.current}<Loupe />{/if}
{#if app.helpOpen}<HelpPanel />{/if}
{#if app.exportOpen}<ExportDialog />{/if}
{#if app.suggestOpen}<SuggestDialog />{/if}
{#if app.settingsOpen}<Settings />{/if}
{#if app.browse}<BrowseDialog />{/if}
{#if app.menu}<ContextMenu onloupe={openLoupe} />{/if}

<div class="toasts" aria-live="polite">
  {#each app.toasts as toast (toast.id)}
    <!-- the pointer only pauses the countdown; the buttons inside do the work -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="toast" class:err={toast.kind === 'err'} animate:flip={{ duration: dur(180) }} transition:fly={{ y: 16, duration: dur(200) }} style="--life:{toast.ms}ms"
      onpointerenter={() => app.holdToast(toast.id)} onpointerleave={() => app.releaseToast(toast.id)} data-t="toast">
      <span class="ti"><Icon name={toast.kind === 'err' ? 'x' : 'check'} size={13} draw /></span>
      <span>{toast.text}</span>
      {#if toast.action}<button class="ghost" onclick={() => { toast.action.fn(); app.dismiss(toast.id); }}>{toast.action.label}</button>{/if}
      <button class="x" onclick={() => app.dismiss(toast.id)} aria-label={t('Dismiss')}>×</button>
      <span class="life" aria-hidden="true"></span>
    </div>
  {/each}
</div>

<style>
  .main { flex: 1; min-height: 0; display: flex; }
  .content { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .toasts { position: fixed; left: 50%; bottom: calc(var(--status-h) + 14px); transform: translateX(-50%); display: flex; flex-direction: column; gap: 6px;
    align-items: center; z-index: 50; pointer-events: none; }
  .toast { position: relative; overflow: hidden; pointer-events: auto; display: flex; align-items: center; gap: 10px; padding: 6px 6px 6px 14px; background: var(--bg-panel); border: 1px solid var(--line-strong);
    border-radius: var(--r-pill); box-shadow: var(--shadow-pop); font-size: 13px; white-space: nowrap; }
  .toast.err { border-color: color-mix(in srgb, var(--bad) 70%, transparent); }
  .toast.err span { color: var(--text); }
  /* the time the toast has left: a thin bar that runs down, and stops while the pointer is on the toast */
  .toast .life { position: absolute; left: 0; right: 0; bottom: 0; height: 2px; background: var(--accent); opacity: 0.55; transform-origin: left;
    animation: life var(--life) linear forwards; }
  .toast.err .life { background: var(--bad); }
  .toast:hover .life { animation-play-state: paused; }
  @keyframes life { to { transform: scaleX(0); } }
  .toast .ti { display: inline-flex; color: var(--ok); }
  .toast.err .ti { color: var(--bad); }
  .toast button { padding: 2px 10px; font-size: 12px; }
  .toast button.ghost { color: var(--accent); }
  .toast .x { background: none; border: 0; color: var(--text-faint); font-size: 16px; padding: 0 8px; }
</style>
