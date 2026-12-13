<script>
  // The filter panel on the left (Ctrl+B hides it): how far the culling is, then every filter with the number of photos
  // it would leave. Filters of one group add up (any checked label), filters of different groups narrow down.
  import { scale } from 'svelte/transition';
  import { app } from '../lib/app.svelte.js';
  import { LABELS, LABEL_COLORS } from '../lib/filter.js';
  import { LEVELS } from '../lib/flags.js';
  import { dur, rise, riseOut, bump, byKey } from '../lib/motion.js';
  import { tip } from '../lib/tip.js';
  import { t, plural } from '../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  const f = $derived(app.filter);
  const c = $derived(app.stats);
  const decided = $derived(c.all - c.unrated);
  const otherDecided = $derived(Math.max(0, decided - c.picked - c.rejected));
  const pct = (n) => (c.all ? (100 * n) / c.all : 0);

  let closed = $state({}); // group key -> folded
  let hoverStar = $state(0);
  let popStar = $state(0); // the star that was just lit by a click: it gives one small spring
  const minStars = $derived(f.status === 'rated' ? f.minRating : 0);

  function setStars(n) {
    if (minStars === n) { f.status = 'all'; popStar = 0; return; }
    popStar = n;
    f.minRating = n;
    f.status = 'rated';
  }
  function toggleLabel(l) {
    f.labels = f.labels.includes(l) ? f.labels.filter((x) => x !== l) : [...f.labels, l];
  }
  const sensIdx = $derived(Math.max(0, LEVELS.findIndex((l) => l.key === app.sensitivity)));

  const FLAGS = [
    { key: 'eyes', icon: 'eyeClosed', name: 'Closed eyes', hint: 'Closed or possibly closed eyes', cls: 'bad' },
    { key: 'blur', icon: 'blur', name: 'Blurry face', hint: 'Blurry face', cls: 'bad' },
    { key: 'soft', icon: 'motion', name: 'Soft or shaken', hint: 'Frames much softer than the sharpest frame of their series (motion blur or missed focus)', cls: '' },
    { key: 'exposure', icon: 'sun', name: 'Exposure', hint: 'Over- or under-exposed frames', cls: '' },
    { key: 'suggested', icon: 'star', name: 'Suggested', hint: 'Suggested best frames', cls: 'ok' },
  ];
</script>

{#snippet head(key, title, active = false)}
  <button class="ghead" aria-expanded={!closed[key]} onclick={() => (closed[key] = !closed[key])}>
    <span class="gchev" class:shut={closed[key]}><Icon name="down" size={12} /></span>
    {title}
    {#if active}<span class="gdot" out:scale={{ duration: dur(120), start: 0 }} aria-label={t('filter on')}></span>{/if}
  </button>
{/snippet}

{#snippet check(on)}
  <span class="box" class:on>{#if on}<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7" pathLength="1" /></svg>{/if}</span>
{/snippet}

<aside class="side" in:rise={{ x: -8, y: 0, duration: 200 }} out:riseOut={{ x: -8, y: 0, duration: 120 }} aria-label={t('Filters')} data-t="sidebar">
  <div class="inner">
    <section class="progress" data-t="progress-cull">
      <p class="ptext"><b use:bump={decided}>{decided}</b> {t('of')} {c.all} {t('decided')}</p>
      <div class="pbar" role="img" aria-label={t('{a} picked, {b} rated, {c} rejected', { a: c.picked, b: otherDecided, c: c.rejected })}>
        <span class="seg-ok" style="transform: scaleX({pct(c.picked) / 100})"></span>
        <span class="seg-acc" style="transform: translateX({pct(c.picked)}%) scaleX({pct(otherDecided) / 100})"></span>
        <span class="seg-bad" style="transform: translateX({pct(c.picked) + pct(otherDecided)}%) scaleX({pct(c.rejected) / 100})"></span>
      </div>
      <p class="legend">
        <span><i class="k ok"></i>{t('Picked')} {c.picked}</span>
        <span><i class="k acc"></i>{t('Rated')} {otherDecided}</span>
        <span><i class="k bad"></i>{t('Rejected')} {c.rejected}</span>
      </p>
    </section>

    <section>
      {@render head('rating', t('Rating'), minStars > 0)}
      {#if !closed.rating}
        <div class="gbody" in:rise={{ y: -4, duration: 200 }}>
          <div class="stars" role="radiogroup" tabindex="-1" aria-label={t('Minimum rating')} onpointerleave={() => (hoverStar = 0)}>
            {#each [1, 2, 3, 4, 5] as n}
              <button role="radio" class="st" class:lit={(hoverStar || minStars) >= n} class:pop={popStar === n && minStars === n && !byKey()} aria-checked={minStars === n}
                aria-label={t(plural(n, '{n} star', '{n} stars (2-4)', '{n} stars'), { n })}
                onpointerenter={() => (hoverStar = n)} onclick={() => setStars(n)} data-t={'minstar-' + n}>★</button>
            {/each}
          </div>
          <p class="sub">{minStars ? t('{n} stars and up', { n: minStars }) : t('Any rating. Click a star to show only photos rated at least that.')}</p>
        </div>
      {/if}
    </section>

    <section>
      {@render head('labels', t('Colour labels'), f.labels.length > 0)}
      {#if !closed.labels}
        <div class="gbody" in:rise={{ y: -4, duration: 200 }}>
          {#each LABELS as l (l)}
            {@const on = f.labels.includes(l)}
            <button class="row" class:zero={!c.labels[l]} role="checkbox" aria-checked={on} onclick={() => toggleLabel(l)} data-t={'lb-' + l}>
              {@render check(on)}
              <span class="ldot" style="--c:{LABEL_COLORS[l]}"></span>
              <span class="rl">{t(l)}</span><span class="rn" use:bump={c.labels[l]}>{c.labels[l]}</span></button>
          {/each}
        </div>
      {/if}
    </section>

    <section>
      {@render head('flags', t('Analysis'), FLAGS.some((x) => f[x.key]))}
      {#if !closed.flags}
        <div class="gbody" in:rise={{ y: -4, duration: 200 }}>
          {#each FLAGS as x (x.key)}
            <button class="row" class:zero={!c[x.key]} role="checkbox" aria-checked={f[x.key]} onclick={() => (f[x.key] = !f[x.key])}
              use:tip={t(x.hint)} data-t={'chip-' + x.key}>
              {@render check(f[x.key])}
              <span class="ri {x.cls}"><Icon name={x.icon} /></span>
              <span class="rl">{t(x.name)}</span><span class="rn" use:bump={c[x.key]}>{c[x.key]}</span></button>
          {/each}
          <p class="sub lbl" id="sens-l">{t('How strict the flags are')}</p>
          <div class="seg3" role="radiogroup" aria-labelledby="sens-l">
            <span class="thumbpos" style="transform: translateX({sensIdx * 100}%)"></span>
            {#each LEVELS as l (l.key)}
              <button role="radio" aria-checked={app.sensitivity === l.key} class:on={app.sensitivity === l.key}
                use:tip={t(l.hint)} onclick={() => app.setSensitivity(l.key)} data-t={'sens-' + l.key}>{t(l.name)}</button>
            {/each}
          </div>
        </div>
      {/if}
    </section>

    <section>
      {@render head('files', t('Files'), f.raw || f.hideRejected)}
      {#if !closed.files}
        <div class="gbody" in:rise={{ y: -4, duration: 200 }}>
          {#if c.raw}
            <button class="row" role="checkbox" aria-checked={f.raw} onclick={() => (f.raw = !f.raw)} data-t="chip-raw">
              {@render check(f.raw)}<span class="rl">{t('Only RAW files')}</span><span class="rn" use:bump={c.raw}>{c.raw}</span></button>
          {/if}
          <button class="row" role="checkbox" aria-checked={f.hideRejected} onclick={() => (f.hideRejected = !f.hideRejected)} data-t="chip-hide">
            {@render check(f.hideRejected)}<span class="rl">{t('Hide rejected photos')}</span><span class="rn" use:bump={c.rejected}>{c.rejected}</span></button>
        </div>
      {/if}
    </section>
  </div>

  {#if app.filtered}
    <div class="foot" in:rise={{ y: 6, duration: 200 }}>
      <span>{t('Showing {a} of {b}', { a: app.view.length, b: app.items.length })}</span>
      <button onclick={() => app.resetFilter()} data-t="resetfilter">{t('Clear filters')}</button>
    </div>
  {/if}
</aside>

<style>
  .side { width: var(--side-w); flex: none; display: flex; flex-direction: column; min-height: 0; background: var(--bg-raised);
    border-right: 1px solid var(--line); overflow: hidden; }
  .inner { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; padding: 6px 0 12px; width: var(--side-w); box-sizing: border-box; }
  section { padding: 4px 12px 6px; }
  section + section { border-top: 1px solid var(--line); }

  .progress { padding: 10px 16px 12px; }
  .ptext { margin: 0 0 8px; color: var(--text-dim); }
  .ptext b { display: inline-block; color: var(--text); font-size: 18px; font-family: var(--font-display); font-weight: 600; margin-right: 2px; }
  .pbar { position: relative; height: 6px; border-radius: 3px; background: var(--bg-sunken); overflow: hidden; box-shadow: inset 0 0 0 1px var(--line); }
  /* three full-width layers placed and stretched with transform (scaleX, then translateX in % of their own width): compositor-only */
  .pbar span { position: absolute; inset: 0; transform-origin: 0 0; transition: transform var(--t-slow) var(--ease-std); }
  .seg-ok { background: var(--ok); } .seg-acc { background: var(--accent); } .seg-bad { background: var(--bad); }
  .legend { display: flex; flex-wrap: wrap; gap: 4px 12px; margin: 8px 0 0; color: var(--text-faint); font-size: 12px; }
  .k { display: inline-block; width: 7px; height: 7px; border-radius: 2px; margin-right: 5px; vertical-align: 1px; }
  .k.ok { background: var(--ok); } .k.acc { background: var(--accent); } .k.bad { background: var(--bad); }

  .ghead { width: 100%; border: 0; background: transparent; padding: 6px 4px; justify-content: flex-start; gap: 6px; color: var(--text); font-weight: 600; }
  .ghead:hover:not(:disabled) { background: transparent; color: var(--text); }
  .ghead:active:not(:disabled) { transform: none; }
  .gchev { display: inline-flex; color: var(--text-faint); transition: transform var(--t-fast) var(--ease-std); }
  .gchev.shut { transform: rotate(-90deg); }
  .gdot { width: 6px; height: 6px; border-radius: 50%; background: var(--accent); margin-left: 2px; animation: dot-in var(--t-med) var(--ease-spring); }
  @keyframes dot-in { from { transform: scale(0); } }
  .gbody { padding: 0 0 4px; }

  .row { width: 100%; border: 0; background: transparent; padding: 4px 6px; border-radius: var(--r-sm); justify-content: flex-start; gap: 8px; color: var(--text-dim); }
  .row:hover:not(:disabled) { background: var(--bg-hover); color: var(--text); }
  .row:active:not(:disabled) { transform: scale(0.99); background: var(--bg-active); }
  .row[aria-checked="true"] { color: var(--text); }
  .row.zero { color: var(--text-faint); }
  .rl { flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rn { color: var(--text-faint); font-size: 12px; min-width: 2ch; text-align: right; }
  .ri { display: inline-flex; color: var(--soft-flag); } .ri.bad { color: var(--bad); } .ri.ok { color: var(--ok); }
  .ldot { width: 10px; height: 10px; border-radius: 50%; background: var(--c); flex: none; }

  /* a check box whose tick is drawn, not switched on */
  .box { width: 14px; height: 14px; flex: none; border-radius: 3px; border: 1px solid var(--line-strong); background: var(--bg-sunken); display: inline-grid;
    place-items: center; transition: background-color var(--t-fast) var(--ease-std), border-color var(--t-fast) var(--ease-std); }
  .box.on { background: var(--accent); border-color: var(--accent); }
  .box svg { width: 12px; height: 12px; fill: none; stroke: var(--accent-ink); stroke-width: 3; stroke-linecap: round; stroke-linejoin: round;
    stroke-dasharray: 1; stroke-dashoffset: 0; animation: tick var(--t-med) var(--ease-out); }
  @keyframes tick { from { stroke-dashoffset: 1; } }

  .stars { display: flex; gap: 2px; padding: 2px 4px; }
  .st { border: 0; background: transparent; padding: 0 3px; font-size: 20px; line-height: 1.2; color: var(--line-strong); }
  .st:hover:not(:disabled) { background: transparent; }
  .st.lit { color: var(--star); }
  .st:active:not(:disabled) { transform: scale(0.88); }
  .st.pop { animation: star-pop var(--t-med) var(--ease-spring); }
  @keyframes star-pop { 50% { transform: scale(1.22); } }
  .sub { margin: 2px 6px 6px; color: var(--text-faint); font-size: 12px; }
  .sub.lbl { margin-top: 10px; color: var(--text-dim); }

  .seg3 { position: relative; display: grid; grid-template-columns: repeat(3, 1fr); padding: 2px; margin: 0 4px 4px; border-radius: var(--r-md);
    background: var(--bg-sunken); border: 1px solid var(--line); }
  .seg3 button { position: relative; z-index: 1; border: 0; background: transparent; padding: 3px 2px; white-space: nowrap; overflow: hidden; justify-content: center; color: var(--text-dim); font-size: 12px; }
  .seg3 button:hover:not(:disabled) { background: transparent; color: var(--text); }
  .seg3 button.on { color: var(--text); }
  .seg3 .thumbpos { position: absolute; top: 2px; bottom: 2px; left: 2px; width: calc((100% - 4px) / 3); border-radius: 4px; background: var(--bg-active);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.35); transition: transform var(--t-med) var(--ease-std); }

  .foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 10px 16px; border-top: 1px solid var(--line);
    color: var(--text-dim); font-size: 12px; width: var(--side-w); box-sizing: border-box; }
  .foot button { padding: 3px 10px; font-size: 12px; }
</style>
