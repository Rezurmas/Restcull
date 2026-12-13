<script>
  // "Suggestions…": the undecided photos sorted into pick / review / reject, each group with its reasons.
  // Applying is one batch (one undo step); "review" is never applied, only selected for a look.
  import { app } from '../lib/app.svelte.js';
  import { plan, classify } from '../lib/suggest.js';
  import { t, plural } from '../lib/i18n.svelte.js';
  import Modal from './Modal.svelte';
  import Icon from './Icon.svelte';

  let apply = $state({ pick: true, reject: true });
  const p = $derived(plan(app.items, apply));
  const SAMPLE = 8;

  const GROUPS = [
    { key: 'pick', name: 'Pick', icon: 'flag', cls: 'g-ok', what: 'gets the pick flag' },
    { key: 'reject', name: 'Reject', icon: 'x', cls: 'g-bad', what: 'is marked rejected' },
    { key: 'review', name: 'Look at these yourself', icon: 'eye', cls: 'g-warn', what: 'is not changed' },
  ];

  // reasons of one group, most common first
  function reasonsOf(list) {
    const m = new Map();
    for (const it of list) {
      const r = reasonFor(it);
      m.set(r, (m.get(r) ?? 0) + 1);
    }
    return [...m].sort((a, b) => b[1] - a[1]);
  }
  const reasonFor = (it) => classify(it)?.reason ?? '';

  function select(list) {
    const ids = new Set(list.map((x) => x.id));
    // the photos have to be in the view to be marked as a selection: clear filters that would hide them
    const shown = new Set(app.view.map((x) => x.id));
    if (list.some((x) => !shown.has(x.id))) app.resetFilter();
    app.sel = ids;
    app.goTo(list[0].id, { keepSel: true });
    app.anchorId = list[0].id;
    app.suggestOpen = false;
  }

  async function run() {
    const n = p.changes.length;
    if (!n) return;
    app.suggestOpen = false;
    await app.mark(p.changes, t('Suggestions applied'));
  }
</script>

<Modal title={t("Suggestions")} wide onclose={() => (app.suggestOpen = false)}>
  <p class="hint">{t('Only photos you have not decided on are sorted (no stars, no reject, no pick). Your own marks are never changed.')}
    {t('Applying is one step:')} <kbd>Ctrl</kbd>+<kbd>Z</kbd> {t('takes it all back.')}</p>

  <div class="groups">
    {#each GROUPS as g (g.key)}
      {@const list = p.groups[g.key]}
      {@const shown = list.length > SAMPLE ? list.slice(0, SAMPLE - 1) : list}
      <section class={g.cls} data-t={'sg-' + g.key}>
        <header>
          {#if g.key !== 'review'}
            <label class="on"><input type="checkbox" bind:checked={apply[g.key]} data-t={'sg-apply-' + g.key} />
              <Icon name={g.icon} /> <b>{t(g.name)}</b></label>
          {:else}
            <span class="on"><Icon name={g.icon} /> <b>{t(g.name)}</b></span>
          {/if}
          <span class="n" data-t={'sg-n-' + g.key}>{list.length}</span>
        </header>
        <ul class="why">
          {#each reasonsOf(list) as [r, n] (r)}<li>{t(r)} <span class="dim">· {n}</span></li>{/each}
          {#if !list.length}<li class="dim">{t('nothing here')}</li>{/if}
        </ul>
        {#if list.length}
          <div class="thumbs">
            {#each shown as it (it.id)}
              <img src="/api/thumb/{it.id}" alt={it.name} title="{it.name} · {t(reasonFor(it))}" loading="lazy" />
            {/each}
            {#if list.length > shown.length}<span class="more">+{list.length - shown.length}</span>{/if}
          </div>
          <button class="ghost" onclick={() => select(list)} data-t={'sg-select-' + g.key}>{t('Select these {n}', { n: list.length })}</button>
        {/if}
        <p class="hint">{t('Each photo here ' + g.what + '.')}</p>
      </section>
    {/each}
  </div>

  <div class="go">
    <button class="primary" disabled={!p.changes.length} onclick={run} data-t="sg-run">
      {p.changes.length ? t('Apply to {n} {photos}', { n: p.changes.length, photos: plural(p.changes.length, t('photo'), t('photos (2-4)'), t('photos')) }) : t('Nothing to apply')}</button>
    <button class="ghost" onclick={() => (app.suggestOpen = false)}>{t('Cancel')}</button>
  </div>
</Modal>

<style>
  .groups { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
  @media (max-width: 720px) { .groups { grid-template-columns: 1fr; } }
  section { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; border: 1px solid var(--line); border-radius: var(--r-md); background: var(--bg-sunken);
    border-top: 3px solid var(--c); }
  section.g-ok { --c: var(--ok); } section.g-bad { --c: var(--bad); } section.g-warn { --c: var(--warn); }
  header { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .on { display: inline-flex; align-items: center; gap: 6px; color: var(--c); }
  .on b { color: var(--text); }
  .n { font-size: 20px; font-variant-numeric: tabular-nums; color: var(--text); }
  .why { list-style: none; margin: 0; padding: 0; font-size: 12px; display: flex; flex-direction: column; gap: 2px; }
  .dim { color: var(--text-faint); }
  .thumbs { display: grid; grid-template-columns: repeat(4, 1fr); gap: 4px; }
  .thumbs img { width: 100%; aspect-ratio: 4 / 3; object-fit: cover; border-radius: var(--r-sm); background: var(--bg-panel); display: block; }
  .more { display: grid; place-items: center; font-size: 12px; color: var(--text-dim); background: var(--bg-panel); border-radius: var(--r-sm); }
  section button { align-self: flex-start; font-size: 12px; }
  .go { display: flex; gap: 8px; justify-content: flex-end; }
</style>
