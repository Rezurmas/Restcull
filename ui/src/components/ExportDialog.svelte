<script>
  import { app } from '../lib/app.svelte.js';
  import { postJSON } from '../lib/api.js';
  import { t } from '../lib/i18n.svelte.js';
  import { rise } from '../lib/motion.js';
  import Modal from './Modal.svelte';

  const saved = (() => { try { return JSON.parse(localStorage.getItem('restcull_export') || localStorage.getItem('culler_export') || '{}'); } catch { return {}; } })();
  let rejDest = $state({ parent: saved.rejParent || '', name: saved.rejName || '' });
  let pickDest = $state({ parent: saved.pickParent || '', name: saved.pickName || '' });
  let minRating = $state(saved.minRating || 4);
  let withRated = $state(saved.withRated ?? true);
  let withPicked = $state(saved.withPicked ?? true);
  let e = $state({ rej: null, pick: null, result: null, busy: false, err: '', learn: null });

  function saveDest() {
    try { localStorage.setItem('restcull_export', JSON.stringify({ rejParent: rejDest.parent, rejName: rejDest.name, pickParent: pickDest.parent, pickName: pickDest.name, minRating, withRated, withPicked })); } catch {}
  }
  const call = (action, dry) =>
    postJSON('/api/export', { dir_id: app.dirId, action, dry_run: dry, min_rating: withRated ? minRating : null, include_picked: withPicked, dest: action === 'move_rejected' ? rejDest : pickDest });
  const learnCall = (body) => postJSON('/api/learn', { dir_id: app.dirId, ...body });

  let seq = 0;
  async function refresh() {
    const mine = ++seq; // only the newest refresh may write the counts
    try {
      const rej = (await call('move_rejected', true)).candidates;
      const pick = (await call('copy_picks', true)).candidates;
      if (mine === seq) { e.rej = rej; e.pick = pick; }
    } catch (x) { if (mine === seq) e.err = String(x.message || x); }
  }
  async function run(action) {
    e.busy = true; e.err = ''; e.result = null;
    try {
      e.result = await call(action, false);
      await refresh();
      if (action === 'move_rejected') await app.loadPhotos(app.dirId);
    } catch (x) { e.err = String(x.message || x); }
    e.busy = false;
  }
  async function runLearn(body) {
    e.busy = true; e.err = '';
    try { e.learn = await learnCall(body); await app.loadPhotos(app.dirId); } catch (x) { e.err = String(x.message || x); }
    e.busy = false;
  }
  function browse(target) {
    app.browse = { start: target.parent, onPick: (p) => { target.parent = p; saveDest(); } };
  }
  refresh();
  learnCall({ dry_run: true }).then((l) => (e.learn = l)).catch(() => {});
</script>

<Modal title={t("Export")} onclose={() => (app.exportOpen = false)}>
  <section>
    <p>{t('Rejected')} <span class="x">✕</span>: <b data-t="nrej">{e.rej ?? '…'}</b></p>
    <label>{t('Folder name')} <input data-t="rejname" bind:value={rejDest.name} onchange={saveDest} placeholder="_rejected" /></label>
    <label>{t('Create in')}
      <span class="row"><input data-t="rejparent" bind:value={rejDest.parent} onchange={saveDest} placeholder={t('next to the photos (default)')} />
      <button type="button" onclick={() => browse(rejDest)}>{t('Browse…')}</button></span></label>
    <button data-t="move" disabled={e.busy || !e.rej} onclick={() => run('move_rejected')}>{t('Move rejected to this folder')}</button>
    <p class="hint">{t('Files (and their .xmp) are moved, never deleted or overwritten.')}</p>
  </section>
  <hr />
  <section>
    <p><label class="inline"><input type="checkbox" data-t="withrated" bind:checked={withRated} onchange={() => { saveDest(); queueMicrotask(refresh); }} /> {t('Rating at least')}</label>
      <select disabled={!withRated} aria-label={t('Rating at least')} bind:value={minRating} onchange={() => { saveDest(); queueMicrotask(refresh); }}>{#each [1, 2, 3, 4, 5] as n}<option value={n}>{n}★</option>{/each}</select>
      <label class="inline"><input type="checkbox" data-t="withpicked" bind:checked={withPicked} onchange={() => { saveDest(); queueMicrotask(refresh); }} /> {t('Picked')}</label>:
      <b data-t="npick">{e.pick ?? '…'}</b></p>
    <label>{t('Folder name')} <input data-t="pickname" bind:value={pickDest.name} onchange={saveDest} placeholder="_picks" /></label>
    <label>{t('Create in')}
      <span class="row"><input data-t="pickparent" bind:value={pickDest.parent} onchange={saveDest} placeholder={t('next to the photos (default)')} />
      <button type="button" onclick={() => browse(pickDest)}>{t('Browse…')}</button></span></label>
    <button data-t="copy" disabled={e.busy || !e.pick} onclick={() => run('copy_picks')}>{t('Copy to this folder')}</button>
  </section>
  <hr />
  <section>
    <p>{t('★ suggestions learn from your ratings: a series with one frame rated ≥ 4★ counts as a decision.')}
      {t('Decisions')}: <b data-t="decisions">{e.learn?.decisions ?? '…'}</b> ({t('need')} {e.learn?.needed ?? 150})</p>
    {#if e.learn?.trained}
      <p class="hint">{t('Pick accuracy (cross-validation): default weights {a}% → learned {b}%', { a: Math.round(e.learn.cv_default * 100), b: Math.round(e.learn.cv_learned * 100) })}{e.learn.adopted ? ' · ' + t('adopted') : ''}</p>
    {/if}
    <div class="row">
      <button data-t="learn" disabled={e.busy || !e.learn || e.learn.decisions < e.learn.needed} onclick={() => runLearn({})}>{t('Tune suggestions to my choices')}</button>
      <button data-t="reset" disabled={e.busy} onclick={() => runLearn({ reset: true })}>{t('Restore default weights')}</button>
    </div>
  </section>
  {#if e.result}
    <p class="ok" in:rise={{ y: -4, duration: 200 }} data-t="result">{e.result.action === 'move_rejected' ? t('Moved') : t('Copied')} {e.result.done}
      · {t('skipped')} {e.result.skipped} · {t('errors')} {e.result.failed}<br /><small>{e.result.folder}</small></p>
  {/if}
  {#if e.err}<p class="err" in:rise={{ y: -4, duration: 200 }}>{e.err}</p>{/if}
</Modal>

<style>
  section { display: flex; flex-direction: column; gap: 6px; }
  label { display: flex; flex-direction: column; gap: 3px; font-size: 12px; color: var(--text-dim); }
  label.inline { display: inline-flex; flex-direction: row; gap: 4px; align-items: center; font-size: 13px; color: var(--text); }
  .row { display: flex; gap: 6px; } .row input { flex: 1; }
  input:not([type]) { width: 100%; box-sizing: border-box; }
  .x { color: var(--bad); }
</style>
