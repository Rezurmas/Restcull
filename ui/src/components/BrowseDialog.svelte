<script>
  import { app } from '../lib/app.svelte.js';
  import { getJSON } from '../lib/api.js';
  import { t } from '../lib/i18n.svelte.js';
  import { kfade } from '../lib/motion.js';
  import Modal from './Modal.svelte';
  import Icon from './Icon.svelte';

  let b = $state({ path: '', parent: null, dirs: [], jpgs: 0, missing: null, err: '' });

  let seq = 0;
  async function go(p, err = '') {
    const mine = ++seq; // answers can arrive out of order: only the last request counts
    try {
      const r = await getJSON('/api/ls?path=' + encodeURIComponent(p));
      if (mine === seq) b = { ...r, err };
    } catch (e) {
      if (mine !== seq) return;
      const msg = String(e.message || e);
      // nothing listed yet (the starting folder cannot be read): show the drives instead of an empty dead end
      if (p && !b.dirs.length && !b.path) go('', msg);
      else b.err = msg;
    }
  }
  function up() {
    // from a drive root we go back to the list of drives
    go(!b.parent || b.parent === b.path ? '' : b.parent);
  }
  function choose() {
    if (b.path) app.browse.onPick(b.path);
    app.browse = null;
  }
  go(app.browse.start || '');
</script>

<Modal title={t("Choose a folder")} front onclose={() => (app.browse = null)}>
  <p class="cur" data-t="browsepath">{b.path || t('This computer')}{#if b.path} · {t('photos (JPG and RAW): {n}', { n: b.jpgs })}{/if}</p>
  <div class="nav">
    <button disabled={!b.path} onclick={up}>{t('↑ Up')}</button>
    <button class="primary" disabled={!b.path} data-t="pick" onclick={choose}>{t('Choose this folder')}</button>
    <button class="ghost" onclick={() => (app.browse = null)}>{t('Cancel')}</button>
  </div>
  {#if b.missing}<p class="err" data-t="browsemissing">{t('Folder not found: {path}', { path: b.missing })}</p>{/if}
  {#if b.err}<p class="err">{b.err}</p>{/if}
  {#key b.path}
  <ul in:kfade={{ duration: 120 }}>
    {#each b.dirs as d (d.path)}
      <li><button onclick={() => go(d.path)}><Icon name="folder" /> {d.name}</button></li>
    {/each}
    {#if !b.dirs.length && !b.err}<li class="hint">{t('(no subfolders)')}</li>{/if}
  </ul>
  {/key}
</Modal>

<style>
  .cur { color: var(--text-dim); word-break: break-all; }
  .err { overflow-wrap: anywhere; }
  .nav { display: flex; gap: 8px; align-items: center; }
  ul { list-style: none; margin: 0; padding: 4px; overflow: auto; max-height: 50vh; border: 1px solid var(--line); border-radius: var(--r-md); background: var(--bg-sunken); }
  li button { width: 100%; text-align: left; background: none; border: 0; padding: 5px 9px; display: flex; gap: 8px; align-items: center; }
  li button:hover:not(:disabled) { background: var(--bg-hover); }
  li.hint { padding: 6px 10px; }
</style>
