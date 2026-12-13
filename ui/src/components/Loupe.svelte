<script>
  import { app } from '../lib/app.svelte.js';
  import { LABELS, LABEL_COLORS } from '../lib/filter.js';
  import { softText, exposureText, isMotion } from '../lib/flags.js';
  import { t, plural } from '../lib/i18n.svelte.js';
  import { fade } from 'svelte/transition';
  import { flip } from 'svelte/animate';
  import { dur, fdur, growFrom, tileRect } from '../lib/motion.js';
  import Pane from './Pane.svelte';
  import Zoom100 from './Zoom100.svelte';
  import Inspector from './Inspector.svelte';
  import Icon from './Icon.svelte';
  import { tip } from '../lib/tip.js';

  let stageW = $state(800);
  let stageH = $state(500);
  const cur = $derived(app.current);
  // pinned photos that still exist (a filter does not remove them: they were pinned on purpose), then the current one
  const pinned = $derived(app.pins.map((id) => app.byId.get(id)).filter((p) => p && p.id !== cur?.id));
  const panes = $derived(cur ? [...pinned, cur] : []);
  const comparing = $derived(pinned.length > 0);
  const cols = $derived(panes.length >= 3 ? (panes.length === 4 ? 2 : 3) : panes.length || 1);
  const rows = $derived(Math.ceil(panes.length / cols) || 1);

  $effect(() => {
    if (cur) app.ensureFaces(cur.id);
    for (const p of pinned) app.ensureFaces(p.id);
  });

  function eyeNote(it) {
    if (it.flag_eyes === 2) return t('eyes closed');
    if (it.flag_eyes === 1) return t('eyes possibly closed');
    return '';
  }
  const stop = (e) => e.stopPropagation();
  let hoverStar = $state(0);
</script>

<!-- a click outside the photo closes the view; the keyboard closes it with Esc or Enter (App) -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="overlay" tabindex="-1" in:fade={{ duration: fdur(160) }} out:fade={{ delay: dur(110), duration: fdur(90) }} onclick={() => (app.loupe = false)} role="dialog" aria-modal="true" aria-label={t('Large view')} data-t="loupe">
    <div class="stage" bind:clientWidth={stageW} bind:clientHeight={stageH} in:growFrom={{ from: app.loupeFrom }} out:growFrom={{ from: () => tileRect(app.view[app.curCard?.start]?.id ?? app.curId), duration: 200 }}>
      {#if comparing}
        {#each panes as p, i (p.id)}
          {@const w = stageW / cols}
          {@const h = stageH / rows}
          <div class="half" style="left:{(i % cols) * w}px;top:{Math.floor(i / cols) * h}px;width:{w}px;height:{h}px;bottom:auto">
            {#if app.zoom100}<Zoom100 ph={p} W={w} H={h} />{:else}<Pane ph={p} W={w} H={h} boxes={app.showBoxes} />{/if}
            <span class="tag" class:now={p.id === cur.id}>{p.id === cur.id ? t('current') : t('pinned')} · {p.name}</span>
          </div>
        {/each}
      {:else}
        <div class="half" style="left:0;width:100%">
          {#if app.zoom100}<Zoom100 ph={cur} W={stageW} H={stageH} />{:else}<Pane ph={cur} W={stageW} H={stageH} boxes={app.showBoxes} />{/if}</div>
      {/if}
      {#if app.inspector}<Inspector ph={cur} />{/if}
    </div>

    {#each [-2, -1, 1, 2] as d}
      {#if app.view[app.fi + d]}<link rel="prefetch" as="image" href="/api/preview/{app.view[app.fi + d].id}" />{/if}
    {/each}

    {#if app.frames.length}
      <div class="strip" onclick={stop} role="presentation">
        {#each app.frames as f (f.id)}
          <button animate:flip={{ duration: dur(200) }} class:cur={f.id === cur.id} class:pinned={app.pins.includes(f.id)} class:rej={f.rating === -1}
            onclick={() => app.goTo(f.id)} title={f.name}>
            <img src="/api/thumb/{f.id}" alt={f.name} />
            <span class="ic">
              {#if f.flag_eyes === 2}<i class="bad"><Icon name="eyeClosed" size={11} /></i>{:else if f.flag_eyes === 1}<i class="warn"><Icon name="eyeClosed" size={11} /></i>{/if}
              {#if f.flag_blur}<i class="info"><Icon name="blur" size={11} /></i>{/if}
              {#if f.flag_soft}<i class="warn" title={softText(f, t)}><Icon name="motion" size={11} /></i>{/if}
              {#if f.flag_exp}<i class="warn" title={exposureText(f, t)}><Icon name="sun" size={11} /></i>{/if}
              {#if f.suggested}<i class="ok"><Icon name="star" size={11} fill /></i>{/if}
              {#if f.pick}<i class="ok"><Icon name="flag" size={11} fill /></i>{/if}
            </span>
            {#if f.label}<span class="flab" style="--c:{LABEL_COLORS[f.label]}"></span>{/if}
            <small>{f.rating > 0 ? '★'.repeat(f.rating) : f.rating === -1 ? '✕' : ''}</small>
          </button>
        {/each}
      </div>
    {/if}

    <div class="cap" onclick={stop} role="presentation" data-t="caption">
      <div class="who">
        <span class="nm">{cur.name}</span>
        {#if cur.raw}<b class="rw">{cur.raw === 2 ? 'RAW+JPG' : 'RAW'}</b>{/if}
        {#if app.frames.length}<span class="dim">{t('frame {a}/{b}', { a: app.fi - app.curCard.start + 1, b: app.curCard.n })}</span>{/if}
      </div>

      <div class="decide" class:fresh={app.fresh.has(cur.id)}>
        <span class="grp stars" role="group" aria-label={t('Rating')} onpointerleave={() => (hoverStar = 0)}>
          {#each [1, 2, 3, 4, 5] as n}
            <button class="st" class:on={(hoverStar || (cur.rating > 0 ? cur.rating : 0)) >= n} class:set={cur.rating >= n} onpointerenter={() => (hoverStar = n)}
              onclick={() => app.rate(n)} use:tip={{ text: t(plural(n, '{n} star', '{n} stars (2-4)', '{n} stars'), { n }), key: String(n) }}
              aria-label={t(plural(n, '{n} star', '{n} stars (2-4)', '{n} stars'), { n })} aria-pressed={cur.rating >= n}>★</button>
          {/each}
          <kbd>1–5</kbd>
        </span>
        <span class="grp">
          <button class="mk rej" class:on={cur.rating === -1} onclick={() => app.rate(-1)} use:tip={{ text: t('Reject'), key: 'X' }} aria-label={t('Reject (X)')} aria-pressed={cur.rating === -1}>
            <Icon name="x" size={14} /> {t('Reject')}</button>
          <button class="mk pk" class:on={cur.pick} onclick={() => app.togglePick()} use:tip={{ text: t('Pick'), key: 'P' }} aria-label={t('Pick (P)')} aria-pressed={cur.pick}>
            <Icon name="flag" size={14} fill={cur.pick} /> {t('Pick')}</button>
        </span>
        <span class="grp labs" role="group" aria-label={t('Colour labels')}>
          {#each LABELS as l, i (l)}
            <button class="dot" class:on={cur.label === l} style="--c:{LABEL_COLORS[l]}" onclick={() => app.setLabel(l)}
              use:tip={i < 4 ? { text: t(l), key: String(6 + i) } : t(l)} aria-label={t(l)} aria-pressed={cur.label === l}></button>
          {/each}
        </span>
      </div>

      <div class="notes">
        {#if cur.suggested}<b class="ok">{t('★ suggested')}</b>{/if}
        {#if eyeNote(cur)}<b class={cur.flag_eyes === 2 ? 'bad' : 'soft'}>{eyeNote(cur)}</b>{/if}
        {#if cur.flag_blur}<b class="bad">{t('blurry face')}</b>{/if}
        {#if cur.flag_soft}<b class="soft" use:tip={softText(cur, t)} data-t="soft-note">{isMotion(cur) ? t('motion blur') : t('soft')}</b>{/if}
        {#if cur.flag_exp}<b class="soft" use:tip={exposureText(cur, t)} data-t="exp-note">{cur.flag_exp === 1 ? t('overexposed') : t('underexposed')}</b>{/if}
        {#if app.zoomTrack != null && !app.zoom100}<span class="dim">{t('face zoom (F)')}</span>{/if}
        {#if app.zoom100}<span class="dim">{t('100 % view (Z): drag, wheel, double click')}</span>{/if}
        {#if comparing}<span class="dim">{t('comparing {n} photos (C pins, Esc unpins)', { n: panes.length })}</span>{/if}
      </div>
    </div>
  </div>

<style>
  .overlay { position: fixed; inset: var(--bar-h) 0 0 0; background: var(--surround); display: flex; flex-direction: column; z-index: 10; }
  .stage { flex: 1; min-height: 0; position: relative; background: var(--stage); }
  .half { position: absolute; top: 0; bottom: 0; overflow: hidden; }
  .tag { position: absolute; top: 10px; left: 10px; z-index: 1; font-size: 11px; padding: 2px 8px; border-radius: var(--r-pill); background: rgba(0, 0, 0, 0.6); color: var(--text-dim); pointer-events: none; }
  .tag.now { color: var(--accent-ink); background: var(--accent); }
  .strip { display: flex; gap: 6px; justify-content: center; padding: 8px 8px 6px; overflow-x: auto; background: var(--bg-raised); border-top: 1px solid var(--line); }
  .strip button { background: var(--bg-control); border: 2px solid transparent; border-radius: 6px; padding: 0; position: relative; flex: none; overflow: hidden;
    transition: border-color var(--t-fast) var(--ease-std), transform var(--t-fast) var(--ease-std); }
  .strip button:hover:not(:disabled) { transform: translateY(-2px); }
  .strip button.cur { border-color: var(--accent); }
  .strip button.pinned { border-color: var(--text-dim); }
  .strip button.rej img { filter: grayscale(0.85) brightness(0.5); }
  .strip img { width: 84px; height: 63px; object-fit: cover; display: block; }
  .strip small { position: absolute; bottom: 1px; right: 4px; font-size: 10px; color: var(--star); text-shadow: 0 0 3px #000; }
  .flab { position: absolute; left: 4px; bottom: 4px; width: 8px; height: 8px; border-radius: 50%; background: var(--c); }
  .ic { position: absolute; left: 2px; top: 2px; display: flex; gap: 2px; }
  .ic i { font-style: normal; background: rgba(0, 0, 0, 0.7); border-radius: var(--r-pill); padding: 2px 3px; display: inline-flex; }
  i.bad, b.bad { color: var(--bad); } i.warn, i.info, b.soft { color: var(--soft-flag); } i.ok, b.ok { color: var(--ok); }

  /* the decision bar: who the photo is on the left, the marks in the middle, what the program noticed on the right */
  .cap { display: grid; grid-template-columns: 1fr auto 1fr; align-items: center; gap: 16px; padding: 8px 14px; background: var(--bg-raised);
    border-top: 1px solid var(--line); font-size: 13px; min-height: 48px; box-sizing: border-box; }
  .who, .notes { display: flex; align-items: center; gap: 10px; min-width: 0; flex-wrap: wrap; }
  .notes { justify-content: flex-end; }
  .cap b { font-weight: 500; }
  .nm { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rw { color: var(--soft-flag); font-size: 11px; font-weight: 600 !important; padding: 1px 6px; border: 1px solid var(--line-strong); border-radius: var(--r-pill); }
  .dim { color: var(--text-faint); }
  .decide { display: flex; align-items: center; gap: 18px; }
  .grp { display: inline-flex; align-items: center; gap: 4px; }
  .grp kbd { margin-left: 6px; }
  .st { border: 0; background: transparent; padding: 0 2px; font-size: 20px; line-height: 1.2; color: var(--line-strong); }
  .st:hover:not(:disabled) { background: transparent; }
  .st.on { color: var(--star); }
  /* only for a mark made just now: the stars do not bounce each time the arrow keys bring up a rated photo */
  .fresh .st.set { animation: pop var(--t-key) var(--ease-spring); }
  .mk { padding: 4px 10px; color: var(--text-dim); }
  .mk.rej.on { color: var(--bad); border-color: color-mix(in srgb, var(--bad) 60%, transparent); background: color-mix(in srgb, var(--bad) 14%, transparent); }
  .mk.pk.on { color: var(--ok); border-color: color-mix(in srgb, var(--ok) 60%, transparent); background: color-mix(in srgb, var(--ok) 14%, transparent); }
  .fresh .mk.on :global(svg) { animation: pop var(--t-key) var(--ease-spring); }
  .labs { gap: 6px; }
  .dot { width: 14px; height: 14px; padding: 0; border-radius: 50%; background: var(--c); opacity: 0.45; border: 2px solid transparent; }
  .dot:hover:not(:disabled) { background: var(--c); opacity: 0.9; transform: scale(1.15); }
  .dot.on { opacity: 1; border-color: var(--text); }
  @media (max-width: 1100px) { .cap { grid-template-columns: 1fr; justify-items: center; } .notes, .who { justify-content: center; } }
</style>
