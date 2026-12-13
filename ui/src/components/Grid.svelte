<script>
  import { app } from '../lib/app.svelte.js';
  import { layout, visibleRange, scrollToIndex, hue } from '../grid.js';
  import { LABEL_COLORS } from '../lib/filter.js';
  import { softText, exposureText } from '../lib/flags.js';
  import { t, plural } from '../lib/i18n.svelte.js';
  import { reduced, fdur, easeOut, shrinkOut, markOut } from '../lib/motion.js';
  import { fade } from 'svelte/transition';
  import Icon from './Icon.svelte';

  let viewport, rowsEl;
  let viewW = $state(1000);
  let viewH = $state(600);
  let scrollTop = $state(0);

  const lay = $derived(layout(viewW, app.thumb));
  const rows = $derived(Math.ceil(app.cards.length / lay.cols));
  const range = $derived(visibleRange(scrollTop, viewH, lay.rowH, rows));
  const visible = $derived.by(() => {
    if (range.last < range.first) return [];
    const a = range.first * lay.cols;
    const b = Math.min(app.cards.length, (range.last + 1) * lay.cols);
    return app.cards.slice(a, b).map((c, k) => ({ c, idx: a + k }));
  });

  $effect(() => { app.cols = lay.cols; });

  // keep the current card in view whenever the cursor or the layout changes
  $effect(() => {
    const i = app.cardIdx;
    if (!viewport || i < 0) return;
    const top = scrollToIndex(i, lay.cols, lay.rowH, viewport.scrollTop, viewH);
    if (top !== viewport.scrollTop) moveScroll(top);
  });

  // The grid follows the cursor with a short glide (animated scrolling helps the eye keep its place: Klein & Bederson).
  // Holding an arrow key (a new move within 90 ms), a long jump and Reduce motion all skip the glide, and a wheel turn or a
  // click on the scroll bar stops it, so the glide never lags behind the keys or fights the user.
  let scrollRaf = 0, lastNav = 0;
  function stopScroll() { cancelAnimationFrame(scrollRaf); scrollRaf = 0; }
  function moveScroll(top) {
    const now = performance.now();
    const fast = now - lastNav < 90;
    lastNav = now;
    stopScroll();
    const from = viewport.scrollTop, dist = top - from;
    if (fast || reduced() || Math.abs(dist) > viewH * 1.5) { viewport.scrollTop = top; return; }
    const step = (ts) => {
      const k = Math.min(1, (ts - now) / 150);
      viewport.scrollTop = from + dist * easeOut(k);
      scrollRaf = k < 1 ? requestAnimationFrame(step) : 0;
    };
    scrollRaf = requestAnimationFrame(step);
  }

  // A new filter, sort order or grouping replaces the tiles at once; a short dip of the rows' opacity tells the eye that the
  // picture changed (one move, not a staged sequence: Heer & Robertson). Marks and the cursor do not trigger it.
  let viewKey = null;
  $effect(() => {
    const key = JSON.stringify([$state.snapshot(app.filter), app.sort, app.grouped, app.dirId]);
    if (viewKey !== null && key !== viewKey && rowsEl && !reduced() && typeof rowsEl.animate === 'function') {
      rowsEl.animate([{ opacity: 0.35 }, { opacity: 1 }], { duration: fdur(160), easing: 'cubic-bezier(0, 0, 0.38, 0.9)' });
    }
    viewKey = key;
  });

  // A thumbnail fades in when it arrives; one that was already in the browser's cache is there at once (no flicker while scrolling).
  function thumbIn(node) {
    const t0 = performance.now();
    const done = () => {
      if (performance.now() - t0 < 40) node.classList.add('instant');
      node.classList.add('in');
    };
    if (node.complete && node.naturalWidth) done();
    else node.addEventListener('load', done, { once: true });
  }

  $effect(() => {
    const ro = new ResizeObserver(() => { viewW = viewport.clientWidth; viewH = viewport.clientHeight; });
    ro.observe(viewport);
    return () => ro.disconnect();
  });

  function cardFlags(c) {
    let e2 = 0, e1 = 0, bl = 0, so = 0, ex = 0;
    for (let i = c.start; i < c.start + c.n; i++) {
      const it = app.view[i];
      if (it.flag_eyes === 2) e2++;
      else if (it.flag_eyes === 1) e1++;
      if (it.flag_blur) bl++;
      if (it.flag_soft) so++;
      if (it.flag_exp) ex++;
    }
    return { e2, e1, bl, so, ex };
  }

  // a series card shows the best decision among its frames
  function cardMarks(c) {
    let rating = null, pick = false, label = null;
    for (let i = c.start; i < c.start + c.n; i++) {
      const it = app.view[i];
      if (it.rating != null && (rating === null || it.rating > rating)) rating = it.rating;
      pick ||= it.pick;
      if (!label && it.label) label = it.label;
    }
    return { rating, pick, label };
  }

  export function openLoupe(id) {
    const img = viewport?.querySelector(`[data-id="${id}"] img`);
    app.loupeFrom = img ? img.getBoundingClientRect() : null;
    app.loupe = true;
  }

  function onClick(e, c) {
    const id = app.view[c.start].id;
    app.clickTile(id, { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey });
  }

  // right click: the menu acts on the selection when the tile is part of it, otherwise on this photo alone
  function onMenu(e, c) {
    e.preventDefault();
    const id = app.view[c.start].id;
    app.goTo(id, { keepSel: app.sel.size > 1 && app.sel.has(id) });
    app.menu = { x: e.clientX, y: e.clientY, id };
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="viewport" in:fade={{ duration: fdur(200) }} bind:this={viewport} onscroll={() => (scrollTop = viewport.scrollTop)} onwheel={stopScroll} onpointerdown={stopScroll} data-t="grid">
  {#if app.dirId !== null && !app.view.length && app.items.length}
    <div class="empty" data-t="empty"><Icon name="filter" size={22} /><p>{t('No photos match the filters.')}</p><button onclick={() => app.resetFilter()}>{t('Clear filters')}</button></div>
  {/if}
  <div class="spacer" style="height: {rows * lay.rowH}px">
    <div class="rows" bind:this={rowsEl} style="top: {range.first * lay.rowH}px; grid-template-columns: repeat({lay.cols}, 1fr); grid-auto-rows: {lay.rowH}px">
      {#each visible as v (v.c.key + ':' + v.c.start)}
        {@const it = app.view[v.c.start]}
        {@const ser = v.c.n > 1}
        {@const m = ser ? cardMarks(v.c) : it}
        {@const fl = ser ? cardFlags(v.c) : { e2: it.flag_eyes === 2 ? 1 : 0, e1: it.flag_eyes === 1 ? 1 : 0, bl: it.flag_blur, so: it.flag_soft, ex: it.flag_exp ? 1 : 0 }}
        <!-- the grid is driven by the global keyboard handler (arrows, Enter), not by per-tile keys -->
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <figure data-id={it.id} class:cur={v.idx === app.cardIdx} class:sel={app.sel.has(it.id)} class:rej={m.rating === -1}
          class:fresh={app.fresh.has(it.id)} class:ser style={ser ? `--h:${hue(v.c.sid)}` : ''} title={it.name}
          onclick={(e) => onClick(e, v.c)} ondblclick={() => openLoupe(it.id)} oncontextmenu={(e) => onMenu(e, v.c)}>
          <div class="frame">
            {#if it.thumb_ok === 1}
              <img decoding="async" src="/api/thumb/{it.id}" alt={it.name} use:thumbIn />
            {:else}
              <div class="ph" class:err={it.thumb_ok === 2}>{it.thumb_ok === 2 ? t('error') : ''}</div>
            {/if}
            {#if ser}<span class="badge" title={t(plural(v.c.n, '{n} frames in this series', '{n} frames in this series (2-4)', '{n} frames in this series'), { n: v.c.n })}><Icon name="stack" size={11} /> {v.c.n}</span>{/if}
            {#if fl.e2 || fl.e1 || fl.bl || fl.so || fl.ex}
              <span class="flags">
                {#if fl.e2}<i class="bad" title={t('closed eyes')} aria-label={t('closed eyes')}><Icon name="eyeClosed" size={12} />{ser ? fl.e2 : ''}</i>{/if}
                {#if fl.e1}<i class="soft" title={t('eyes possibly closed')} aria-label={t('eyes possibly closed')}><Icon name="eyeClosed" size={12} />{ser ? fl.e1 : ''}</i>{/if}
                {#if fl.bl}<i class="bad" title={t('blurry face')} aria-label={t('blurry face')}><Icon name="blur" size={12} />{ser ? fl.bl : ''}</i>{/if}
                {#if fl.so}<i class="soft" title={ser ? t('much softer than the sharpest frame of the series') : softText(it, t)} aria-label={ser ? t('soft frames in the series') : softText(it, t)}><Icon name="motion" size={12} />{ser ? fl.so : ''}</i>{/if}
                {#if fl.ex}<i class="soft" title={ser ? t('exposure flagged') : exposureText(it, t)} aria-label={ser ? t('exposure flagged') : exposureText(it, t)}><Icon name="sun" size={12} />{ser ? fl.ex : ''}</i>{/if}
              </span>
            {/if}
            {#if it.raw}<span class="rawtag" data-t="rawtag" title={it.raw === 2 ? t('RAW + JPG: marks and export apply to both files') : t('RAW file (preview taken from inside the file)')}>{it.raw === 2 ? 'RAW+JPG' : 'RAW'}</span>{/if}
            {#if m.pick}
              <span class="pick" out:markOut title={t('Picked (P)')} aria-label={t('picked')}><Icon name="flag" size={12} fill />
                <!-- a grease-pencil ring around the flag, drawn when the photo is picked -->
                <svg class="ring" viewBox="0 0 32 32" aria-hidden="true"><path pathLength="1" d="M17 3.5c7 .3 11.6 5.2 11.2 12.1-.4 7.4-6.4 12.2-13.3 11.8C8 27 3.6 21.6 4 15 4.4 8.6 9.6 4.4 15.6 4.6c2.2.1 3.6.5 4.6 1" /></svg>
              </span>
            {/if}
            {#if app.sel.has(it.id)}<span class="check" out:shrinkOut><Icon name="check" size={12} draw /></span>{/if}
            {#if m.rating === -1}
              <!-- rejected: crossed out with two pencil strokes, as on a contact sheet -->
              <svg class="cross" out:markOut viewBox="0 0 100 75" preserveAspectRatio="none" aria-label={t('rejected')} role="img">
                <path pathLength="1" d="M13 10C33 26 58 45 87 66" /><path pathLength="1" d="M86 9C64 27 39 47 14 66" /></svg>
            {/if}
          </div>
          <figcaption>
            {#if m.label}<span class="lab" style="--c:{LABEL_COLORS[m.label]}" title={t(m.label)} aria-label={t('{l} label', { l: t(m.label) })}></span>{/if}
            <span class="nm">{it.name}</span>
            {#key m.rating}<b class="stars" class:r={m.rating === -1} aria-label={m.rating > 0 ? t(plural(m.rating, '{n} star', '{n} stars (2-4)', '{n} stars'), { n: m.rating }) : undefined}>{m.rating > 0 ? '★'.repeat(m.rating) : ''}</b>{/key}
          </figcaption>
        </figure>
      {/each}
    </div>
  </div>
</div>

<style>
  .viewport { flex: 1; min-height: 0; overflow-y: auto; position: relative; padding: 0 6px; scrollbar-color: var(--line-strong) transparent; }
  .spacer { position: relative; }
  .rows { position: absolute; left: 0; right: 0; display: grid; }
  .empty { position: absolute; inset: 60px 0 auto; display: flex; flex-direction: column; align-items: center; gap: 10px; color: var(--text-dim); z-index: 1;
    animation: empty-in var(--t-slow) var(--ease-out); }
  .empty :global(svg) { color: var(--text-faint); }
  .empty p { margin: 0; }
  @keyframes empty-in { from { opacity: 0; transform: translateY(6px); } }
  figure { margin: 0; padding: 5px; box-sizing: border-box; cursor: pointer; position: relative; border-radius: var(--r-md);
    transition: background-color var(--t-instant) var(--ease-std); }
  figure:hover { background: var(--bg-raised); }
  figure.ser { box-shadow: inset 3px 0 0 hsl(var(--h) 30% 52%); }
  figure.cur { background: var(--bg-raised); box-shadow: inset 0 0 0 2px var(--accent); }
  figure.ser.cur { box-shadow: inset 3px 0 0 hsl(var(--h) 30% 52%), inset 0 0 0 2px var(--accent); }
  figure.sel { background: var(--accent-soft); }
  figure.sel.cur { background: color-mix(in srgb, var(--accent) 20%, transparent); }
  .frame { position: relative; border-radius: var(--r-sm); overflow: hidden; background: var(--bg-control); aspect-ratio: 4 / 3; }
  img { width: 100%; height: 100%; object-fit: cover; display: block; opacity: 0; transition: opacity var(--t-med) var(--ease-out), filter var(--t-med) var(--ease-std); }
  :global(img.in) { opacity: 1; }
  :global(img.instant) { transition: none; }
  figure.rej img { filter: grayscale(0.85) brightness(0.5); }
  .ph { width: 100%; height: 100%; display: grid; place-items: center; color: var(--text-faint); font-size: 12px;
    background: linear-gradient(100deg, var(--bg-control) 30%, var(--bg-hover) 50%, var(--bg-control) 70%) 0 0 / 300% 100%;
    animation: shimmer var(--t-shimmer) linear infinite; }
  .ph.err { animation: none; color: var(--bad); }
  @keyframes shimmer { from { background-position: 100% 0; } to { background-position: -50% 0; } }
  .badge, .flags i, .rawtag, .pick, .check { position: absolute; background: rgba(22, 22, 22, 0.86); border-radius: var(--r-pill); font-size: 11px; line-height: 1; }
  .badge { top: 6px; right: 6px; padding: 3px 7px; color: var(--text); display: inline-flex; gap: 3px; align-items: center; }
  .flags { position: absolute; left: 6px; bottom: 6px; display: flex; gap: 4px; }
  .flags i { position: static; font-style: normal; padding: 3px 6px; display: inline-flex; gap: 3px; align-items: center; }
  i.bad { color: var(--bad); } i.soft { color: var(--soft-flag); }
  .rawtag { left: 6px; top: 6px; padding: 3px 6px; font-weight: 600; letter-spacing: 0.02em; color: var(--soft-flag); font-size: 10px; }
  .pick { right: 11px; bottom: 11px; padding: 4px; color: var(--ok); overflow: visible; }
  .check { left: calc(50% - 9px); top: 6px; padding: 3px; background: var(--accent); color: var(--accent-ink); animation: pop var(--t-med) var(--ease-spring); }
  figcaption { display: flex; align-items: center; gap: 5px; font-size: 11px; color: var(--text-dim); height: 20px; line-height: 20px; padding: 0 2px; }
  .nm { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  figure.cur .nm { color: var(--text); }
  .lab { width: 9px; height: 9px; border-radius: 50%; background: var(--c); flex: none; }
  .stars { color: var(--star); font-weight: normal; letter-spacing: -0.5px; display: inline-block; }

  /* grease pencil: strokes with round ends, drawn with stroke-dashoffset (pathLength = 1) */
  .ring, .cross { position: absolute; pointer-events: none; fill: none; stroke-linecap: round; stroke-linejoin: round; overflow: visible; }
  .ring { left: -8px; top: -8px; width: calc(100% + 16px); height: calc(100% + 16px); stroke: var(--ok); stroke-width: 2.4; stroke-dasharray: 1; }
  /* the frame is always 4:3 like the viewBox, so the strokes scale evenly with the thumbnail, like a mark on the print */
  .cross { inset: 0; width: 100%; height: 100%; stroke: var(--bad); stroke-width: 2.2; opacity: 0.92; stroke-dasharray: 1; }

  /* mark animations only for photos just changed (tiles are re-created while scrolling) */
  /* keyboard marks (tier 0) are short and have no delays; marks made in a quick series are not animated at all (app.markFresh) */
  .fresh .stars, .fresh .lab, .fresh .pick { animation: pop var(--t-key) var(--ease-spring); }
  .fresh .ring { animation: draw var(--t-key) var(--ease-out) backwards; }
  .fresh .cross path { animation: draw var(--t-key) var(--ease-out) backwards; }
  .fresh .cross path + path { animation-delay: calc(var(--t-key) / 2); }
  .fresh.rej img { transition-duration: var(--t-fast); }
  @keyframes draw { from { stroke-dashoffset: 1; } to { stroke-dashoffset: 0; } }
</style>
