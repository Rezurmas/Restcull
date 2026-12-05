<script>
  import { onMount, tick } from 'svelte';
  import { layout, visibleRange, scrollToIndex, moveIndex, ratingForKey, buildCards, seriesCard, hue, fitRect, zoomTransform, nextZoomTrack } from './grid.js';

  let path = $state('');
  let progress = $state(null);
  let dirs = $state([]);
  let dirId = $state(null);
  let items = $state([]);
  let total = $state(0);
  let error = $state('');
  let fi = $state(0); // index of the selected photo in items (flat)
  let preview = $state(false);
  let grouped = $state(true);
  let setupMsg = $state('');
  let helpOpen = $state(false);
  let browse = $state(null); // { path, parent, dirs, jpgs, err, onPick }
  const saved = (() => { try { return JSON.parse(localStorage.getItem('restcull_export') || localStorage.getItem('culler_export') || '{}'); } catch { return {}; } })();
  let rejDest = $state({ parent: saved.rejParent || '', name: saved.rejName || '' });
  let pickDest = $state({ parent: saved.pickParent || '', name: saved.pickName || '' });
  function saveDest() {
    localStorage.setItem('restcull_export', JSON.stringify({ rejParent: rejDest.parent, rejName: rejDest.name, pickParent: pickDest.parent, pickName: pickDest.name }));
  }
  let exp = $state(null); // export dialog: { rej, pick, minRating, result, busy }
  let pin = $state(null); // id of the photo pinned for comparison (key C)
  let faceCache = $state({}); // photo id -> { faces: [...] }
  let zoomTrack = $state(null); // face being zoomed (key F); kept when the frame changes
  let showBoxes = $state(true); // face boxes (key B)
  let stageW = $state(800);
  let stageH = $state(500);

  let viewport;
  let viewW = $state(1000);
  let viewH = $state(600);
  let scrollTop = $state(0);

  const busy = $derived(progress && ['scan', 'thumbs', 'series', 'analyze', 'rank'].includes(progress.phase) && !progress.finished);
  const pct = $derived(progress && progress.total > 0 ? Math.round((100 * progress.done) / progress.total) : 0);
  const built = $derived(buildCards(items, grouped));
  const cards = $derived(built.cards);
  const cardIdx = $derived(items.length ? built.cardOf[Math.min(fi, items.length - 1)] : 0);
  const lay = $derived(layout(viewW));
  const rows = $derived(Math.ceil(cards.length / lay.cols));
  const range = $derived(visibleRange(scrollTop, viewH, lay.rowH, rows));
  const visible = $derived.by(() => {
    if (range.last < range.first) return [];
    const a = range.first * lay.cols;
    const b = Math.min(cards.length, (range.last + 1) * lay.cols);
    return cards.slice(a, b).map((c, k) => ({ c, idx: a + k }));
  });
  const current = $derived(items[fi]);
  const curCard = $derived(cards[cardIdx]);
  const frames = $derived(curCard && curCard.n > 1 ? items.slice(curCard.start, curCard.start + curCard.n) : []);
  const pinned = $derived(pin != null ? items.find((x) => x.id === pin) : null);
  const nSeries = $derived(cards.filter((c) => c.n > 1).length);

  async function exportCall(action, dry, min = 4) {
    const r = await fetch('/api/export', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ dir_id: dirId, action, dry_run: dry, min_rating: min, dest: action === 'move_rejected' ? rejDest : pickDest }),
    });
    const t = await r.text();
    if (!r.ok) throw new Error(t);
    return JSON.parse(t);
  }
  async function learnCall(body) {
    const r = await fetch('/api/learn', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ dir_id: dirId, ...body }) });
    const t = await r.text();
    if (!r.ok) throw new Error(t);
    return JSON.parse(t);
  }
  async function runLearn(body) {
    exp.busy = true; exp.err = '';
    try {
      exp.learn = await learnCall(body);
      await loadPhotos(dirId);
    } catch (e) { exp.err = String(e.message || e); }
    exp.busy = false;
  }
  async function openBrowse(start, onPick) {
    browse = { path: start || '', parent: null, dirs: [], jpgs: 0, err: '', onPick };
    await browseTo(start || '');
  }
  async function browseTo(p) {
    try {
      const r = await fetch('/api/ls?path=' + encodeURIComponent(p));
      const t = await r.text();
      if (!r.ok) { browse.err = t; return; }
      const j = JSON.parse(t);
      browse = { ...j, err: '', onPick: browse.onPick };
    } catch (e) { browse.err = String(e.message || e); }
  }
  function browseUp() {
    // from a drive root we go back to the list of drives
    const par = browse.parent;
    browseTo(!par || par === browse.path ? '' : par);
  }
  function pickBrowse() {
    if (browse.path) browse.onPick(browse.path);
    browse = null;
  }
  async function openExport() {
    exp = { rej: null, pick: null, minRating: 4, result: null, busy: false, err: '', learn: null };
    try {
      exp.rej = (await exportCall('move_rejected', true)).candidates;
      exp.pick = (await exportCall('copy_picks', true, exp.minRating)).candidates;
      exp.learn = await learnCall({ dry_run: true });
    } catch (e) { exp.err = String(e.message || e); }
  }
  async function refreshPick() {
    try { exp.pick = (await exportCall('copy_picks', true, exp.minRating)).candidates; } catch (e) { exp.err = String(e.message || e); }
  }
  async function runExport(action) {
    exp.busy = true; exp.err = ''; exp.result = null;
    try {
      exp.result = await exportCall(action, false, exp.minRating);
      exp.rej = (await exportCall('move_rejected', true)).candidates;
      exp.pick = (await exportCall('copy_picks', true, exp.minRating)).candidates;
      if (action === 'move_rejected') await loadPhotos(dirId);
    } catch (e) { exp.err = String(e.message || e); }
    exp.busy = false;
  }

  async function ensureFaces(id) {
    if (faceCache[id]) return;
    faceCache[id] = { faces: [] }; // guard against fetching twice
    const r = await fetch(`/api/faces/${id}`);
    if (r.ok) faceCache[id] = await r.json();
    else delete faceCache[id];
  }

  $effect(() => {
    if (preview && current) {
      ensureFaces(current.id);
      if (pinned) ensureFaces(pinned.id);
    }
  });

  function eyeNote(it) {
    if (it.flag_eyes === 2) return 'eyes closed';
    if (it.flag_eyes === 1) return 'eyes probably closed';
    return '';
  }

  function cardFlags(c) {
    let e2 = 0, e1 = 0, bl = 0;
    for (let i = c.start; i < c.start + c.n; i++) {
      const it = items[i];
      if (it.flag_eyes === 2) e2++;
      else if (it.flag_eyes === 1) e1++;
      if (it.flag_blur) bl++;
    }
    return { e2, e1, bl };
  }

  function bestRating(c) {
    let best = null;
    for (let i = c.start; i < c.start + c.n; i++) {
      const r = items[i].rating;
      if (r != null && (best === null || r > best)) best = r;
    }
    return best;
  }

  async function loadPhotos(id) {
    const keepId = items[fi]?.id;
    dirId = id;
    const all = [];
    let key = null, last = null;
    for (;;) {
      const q = key === null ? '' : `&after_key=${key}&after_id=${last}`;
      const r = await fetch(`/api/photos?dir=${id}&limit=1000${q}`);
      if (!r.ok) { error = await r.text(); return; }
      const data = await r.json();
      total = data.total;
      if (data.items.length === 0) break;
      all.push(...data.items);
      const tail = data.items[data.items.length - 1];
      key = tail.order_key; last = tail.id;
    }
    items = all;
    const k = keepId ? all.findIndex((x) => x.id === keepId) : -1;
    fi = k >= 0 ? k : Math.min(fi, Math.max(0, all.length - 1));
  }

  async function refreshState() {
    const r = await fetch('/api/state');
    if (!r.ok) return;
    const j = await r.json();
    dirs = j.dirs;
    setupMsg = j.setup || '';
  }

  async function init() {
    await refreshState();
    if (dirs.length && dirId === null) await loadPhotos(dirs[dirs.length - 1].id);
  }

  async function startScan() {
    error = '';
    const r = await fetch('/api/dirs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path }),
    });
    if (!r.ok) error = await r.text();
  }

  async function rate(value) {
    const it = items[fi];
    if (!it) return;
    const before = it.rating;
    const next = value === it.rating ? 0 : value; // the same rating again = clearing
    it.rating = next === 0 ? null : next;
    const r = await fetch('/api/rate', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ photo_id: it.id, rating: next }),
    });
    if (!r.ok) { it.rating = before; error = await r.text(); }
  }

  function onScroll() { scrollTop = viewport.scrollTop; }

  function measure() {
    if (!viewport) return;
    viewW = viewport.clientWidth;
    viewH = viewport.clientHeight;
  }

  async function goto(i) {
    fi = Math.max(0, Math.min(items.length - 1, i));
    await tick();
    if (viewport) {
      const t = scrollToIndex(cardIdx, lay.cols, lay.rowH, viewport.scrollTop, viewH);
      if (t !== viewport.scrollTop) viewport.scrollTop = t;
    }
  }

  function gotoCard(c) {
    if (c < 0 || c >= cards.length) return;
    goto(cards[c].start);
  }

  function onKey(e) {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === '?') { helpOpen = !helpOpen; return; }
    if (browse) { if (e.key === 'Escape') browse = null; return; }
    if (exp) { if (e.key === 'Escape') exp = null; return; }
    if (!items.length) return;
    const k = e.key;
    if (k === 'Escape') { preview = false; return; }
    if (k === 'b' || k === 'B') { showBoxes = !showBoxes; return; }
    if (k === 'f' || k === 'F') {
      preview = true;
      zoomTrack = nextZoomTrack(faceCache[items[fi].id]?.faces ?? [], zoomTrack);
      return;
    }
    if (k === 'Enter') { preview = !preview; e.preventDefault(); return; }
    if (k === 'g' || k === 'G') { grouped = !grouped; goto(fi); return; }
    if (k === 'c' || k === 'C') { pin = pin === items[fi].id ? null : items[fi].id; return; }
    if (k === 'n' || k === 'N' || k === 'p' || k === 'P') {
      const c = seriesCard(cards, cardIdx, k.toLowerCase() === 'n' ? 1 : -1);
      if (c >= 0) gotoCard(c);
      return;
    }
    if (k.startsWith('Arrow')) {
      e.preventDefault();
      if (preview) {
        if (k === 'ArrowLeft') goto(fi - 1);
        else if (k === 'ArrowRight') goto(fi + 1);
      } else {
        gotoCard(moveIndex(cardIdx, k, lay.cols, cards.length));
      }
      return;
    }
    const v = ratingForKey(k);
    if (v !== null) { e.preventDefault(); rate(v); }
  }

  function stars(r) {
    if (r === -1) return '✕';
    return r ? '★'.repeat(r) : '';
  }

  onMount(() => {
    init();
    const es = new EventSource('/api/events');
    es.onmessage = async (e) => {
      const p = JSON.parse(e.data);
      progress = p;
      if (p.finished) {
        await refreshState();
        if (p.dir_id) await loadPhotos(p.dir_id);
      }
    };
    const setupTimer = setInterval(() => { if (setupMsg) refreshState(); }, 3000);
    const ro = new ResizeObserver(measure);
    ro.observe(viewport);
    measure();
    return () => { es.close(); ro.disconnect(); clearInterval(setupTimer); };
  });
</script>

<svelte:window onkeydown={onKey} />

<header>
  <strong>Restcull</strong>
  <form onsubmit={(e) => { e.preventDefault(); startScan(); }}>
    <input bind:value={path} placeholder="Path to the photo folder" size="50" />
    <button type="button" data-t="browse" onclick={() => openBrowse(path, (p) => (path = p))}>Browse…</button>
    <button disabled={busy || !path.trim()}>Scan</button>
  </form>
  {#each dirs as d}
    <button class="link" onclick={() => loadPhotos(d.id)}>{d.path.split('\\').pop()} ({d.photos})</button>
  {/each}
  {#if dirId !== null}
    <span class="meta">{total} photos · {nSeries} series · {fi + 1}/{items.length}</span>
    <button class="link" onclick={openExport} title="Move rejected / copy the best">Export…</button>
    <button class="tog" class:on={grouped} onclick={() => { grouped = !grouped; goto(fi); }} title="G">Series {grouped ? 'on' : 'off'}</button>
  {/if}
  {#if error}<span class="err">{error}</span>{/if}
  <button class="helpbtn" data-t="help" onclick={() => (helpOpen = !helpOpen)} title="Shortcuts and quick guide (key ?)">? Help</button>
</header>

{#if helpOpen}
  <aside class="help" data-t="helppanel">
    <button class="x" onclick={() => (helpOpen = false)} aria-label="Close">×</button>
    <h3>How it works</h3>
    <p>1. Type a folder or click <b>Browse…</b>, then <b>Scan</b>. Photos appear right away, face analysis catches up in the background.</p>
    <p>2. Rate with the keyboard. Ratings are saved next to the photos in <code>.xmp</code> files, originals stay untouched.</p>
    <p>3. When you are done: <b>Export…</b> moves the rejected and copies the best (nothing is deleted).</p>
    <h4>Rating</h4>
    <dl>
      <dt>1–5</dt><dd>star rating (the same key again removes it)</dd>
      <dt>0</dt><dd>clears the rating</dd>
      <dt>X</dt><dd>reject the photo</dd>
    </dl>
    <h4>Moving around</h4>
    <dl>
      <dt>← ↑ → ↓</dt><dd>move between photos</dd>
      <dt>Enter / Esc</dt><dd>open / close the large preview</dd>
      <dt>G</dt><dd>series collapsed / expanded</dd>
      <dt>N / P</dt><dd>next / previous series</dd>
    </dl>
    <h4>In the preview</h4>
    <dl>
      <dt>← →</dt><dd>previous / next frame of the series</dd>
      <dt>C</dt><dd>pin a frame and compare side by side</dd>
      <dt>F</dt><dd>zoom to a face (F again: next face)</dd>
      <dt>B</dt><dd>face boxes on / off</dd>
    </dl>
    <h4>Badges</h4>
    <dl>
      <dt class="r">👁</dt><dd>closed eyes (yellow: possible)</dd>
      <dt class="b">🔍</dt><dd>blurry face</dd>
      <dt class="s">★</dt><dd>suggested best frame in a series (only a hint)</dd>
      <dt class="w">RAW</dt><dd>a RAW file; <b>RAW+JPG</b> is a pair with the same name: rating, moving and copying apply to both files</dd>
    </dl>
    <p class="hint">The <b>?</b> key shows and hides this panel.</p>
  </aside>
{/if}

{#if browse}
  <div class="overlay modal front" onclick={() => (browse = null)} role="presentation">
    <div class="dlg browse" onclick={(e) => e.stopPropagation()} role="dialog" aria-label="Choose a folder">
      <h3>Choose a folder</h3>
      <p class="cur" data-t="browsepath">{browse.path || 'This computer'}{#if browse.path} · photos (JPG and RAW): {browse.jpgs}{/if}</p>
      <div class="bnav">
        <button disabled={!browse.path} onclick={browseUp}>↑ Up</button>
        <button disabled={!browse.path} data-t="pick" onclick={pickBrowse}>Choose this folder</button>
        <button class="link" onclick={() => (browse = null)}>Cancel</button>
      </div>
      {#if browse.err}<p class="err">{browse.err}</p>{/if}
      <ul class="blist">
        {#each browse.dirs as d (d.path)}
          <li><button onclick={() => browseTo(d.path)}>📁 {d.name}</button></li>
        {/each}
        {#if !browse.dirs.length && !browse.err}<li class="hint">(no subfolders)</li>{/if}
      </ul>
    </div>
  </div>
{/if}

{#if setupMsg}<p class="meta status setup" data-t="setup">{setupMsg}</p>{/if}

{#if progress && ['scan', 'thumbs', 'series', 'analyze', 'rank'].includes(progress.phase) && (busy || progress.finished)}
  <div class="bar" role="progressbar" aria-valuenow={pct} aria-valuemin="0" aria-valuemax="100">
    <div class="fill" style="width: {busy ? pct : 100}%"></div>
  </div>
  <p class="meta status">
    {({ scan: 'Scan', thumbs: 'Thumbnails', series: 'Series', analyze: 'Face analysis', rank: 'Ranking' })[progress.phase]}: {progress.done} / {progress.total}
    {#if progress.finished}
      · new {progress.new} · changed {progress.changed} · unchanged {progress.unchanged}
      · missing {progress.missing} · skipped {progress.skipped} · errors {progress.failed}
    {/if}
  </p>
{/if}

<div class="viewport" bind:this={viewport} onscroll={onScroll}>
  <div class="spacer" style="height: {rows * lay.rowH}px">
    <div class="rows" style="top: {range.first * lay.rowH}px; grid-template-columns: repeat({lay.cols}, 1fr); grid-auto-rows: {lay.rowH}px">
      {#each visible as v (v.c.key + ":" + v.c.start)}
        {@const it = items[v.c.start]}
        {@const r = v.c.n > 1 ? bestRating(v.c) : it.rating}
        <figure class:sel={v.idx === cardIdx} class:rej={r === -1} class:ser={v.c.n > 1} title={it.name}
          style={v.c.n > 1 ? `--h:${hue(v.c.sid)}` : ''}
          onclick={() => goto(v.c.start)} ondblclick={() => (preview = true)}>
          {#if it.thumb_ok === 1}
            <img decoding="async" src="/api/thumb/{it.id}" alt={it.name} />
          {:else}
            <div class="ph">{it.thumb_ok === 2 ? 'error' : '…'}</div>
          {/if}
          {#if v.c.n > 1}<span class="badge">×{v.c.n}</span>{/if}
          {#if true}
            {@const fl = v.c.n > 1 ? cardFlags(v.c) : { e2: it.flag_eyes === 2 ? 1 : 0, e1: it.flag_eyes === 1 ? 1 : 0, bl: it.flag_blur }}
            {#if fl.e2 || fl.e1 || fl.bl}
              <span class="flags">
                {#if fl.e2}<i class="r" title="closed eyes">👁{v.c.n > 1 ? fl.e2 : ''}</i>{/if}
                {#if fl.e1}<i class="y" title="eyes probably closed">👁{v.c.n > 1 ? fl.e1 : ''}</i>{/if}
                {#if fl.bl}<i class="b" title="blurry face">🔍{v.c.n > 1 ? fl.bl : ''}</i>{/if}
              </span>
            {/if}
          {/if}
          {#if it.raw}<span class="rawtag" data-t="rawtag" title={it.raw === 2 ? 'RAW + JPG: rating and export apply to both files' : 'RAW file (preview taken from inside the file)'}>{it.raw === 2 ? 'RAW+JPG' : 'RAW'}</span>{/if}
          <figcaption><span>{it.name}</span><b class:r={r === -1}>{stars(r)}</b></figcaption>
        </figure>
      {/each}
    </div>
  </div>
</div>

{#if exp}
  <div class="overlay modal" onclick={() => (exp = null)} role="presentation">
    <div class="dlg" onclick={(e) => e.stopPropagation()} role="dialog" aria-label="Export">
      <h3>Export</h3>
      <p>Rejected (✕): <b>{exp.rej ?? '…'}</b></p>
      <div class="dest">
        <label>Folder name <input data-t="rejname" bind:value={rejDest.name} onchange={saveDest} placeholder="_rejected" /></label>
        <label>Create in
          <span class="row"><input data-t="rejparent" bind:value={rejDest.parent} onchange={saveDest} placeholder="next to the photos (default)" />
          <button type="button" onclick={() => openBrowse(rejDest.parent || path, (p) => { rejDest.parent = p; saveDest(); })}>Browse…</button></span></label>
      </div>
      <button data-t="move" disabled={exp.busy || !exp.rej} onclick={() => runExport('move_rejected')}>
        Move rejected to this folder</button>
      <p class="hint">Files (and their .xmp) are moved, never deleted or overwritten.</p>
      <p>Rating at least
        <select bind:value={exp.minRating} onchange={refreshPick}>{#each [1, 2, 3, 4, 5] as n}<option value={n}>{n}★</option>{/each}</select>:
        <b>{exp.pick ?? '…'}</b></p>
      <div class="dest">
        <label>Folder name <input data-t="pickname" bind:value={pickDest.name} onchange={saveDest} placeholder="_picks" /></label>
        <label>Create in
          <span class="row"><input data-t="pickparent" bind:value={pickDest.parent} onchange={saveDest} placeholder="next to the photos (default)" />
          <button type="button" onclick={() => openBrowse(pickDest.parent || path, (p) => { pickDest.parent = p; saveDest(); })}>Browse…</button></span></label>
      </div>
      <button data-t="copy" disabled={exp.busy || !exp.pick} onclick={() => runExport('copy_picks')}>
        Copy to this folder</button>
      <hr />
      <p>★ suggestions learn from your ratings: a series with one frame rated ≥ 4★ counts as a decision.
        Decisions: <b data-t="decisions">{exp.learn?.decisions ?? '…'}</b> (need {exp.learn?.needed ?? 150})</p>
      {#if exp.learn?.trained}
        <p class="hint">Pick accuracy (cross-validation): default weights {Math.round(exp.learn.cv_default * 100)}% → learned {Math.round(exp.learn.cv_learned * 100)}%{exp.learn.adopted ? ' · adopted' : ''}</p>
      {/if}
      <button data-t="learn" disabled={exp.busy || !exp.learn || exp.learn.decisions < exp.learn.needed} onclick={() => runLearn({})}>Tune suggestions to my choices</button>
      <button data-t="reset" disabled={exp.busy} onclick={() => runLearn({ reset: true })}>Restore default weights</button>
      {#if exp.result}
        <p class="ok" data-t="result">{exp.result.action === 'move_rejected' ? 'Moved' : 'Copied'} {exp.result.done}
          · skipped {exp.result.skipped} · errors {exp.result.failed}<br /><small>{exp.result.folder}</small></p>
      {/if}
      {#if exp.err}<p class="err">{exp.err}</p>{/if}
      <button class="link" onclick={() => (exp = null)}>Close</button>
    </div>
  </div>
{/if}

{#snippet pane(ph, W, H, boxes)}
  {@const fit = fitRect(W, H, ph.width, ph.height)}
  {@const fcs = faceCache[ph.id]?.faces ?? []}
  {@const zf = zoomTrack == null ? null : fcs.find((f) => f.track === zoomTrack)}
  {@const z = zoomTransform(fit, W, H, zf ? zf.box : null)}
  <div class="zw" style="left:{fit.left}px;top:{fit.top}px;width:{fit.w}px;height:{fit.h}px;transform:translate({z.tx}px,{z.ty}px) scale({z.s})">
    <img src="/api/preview/{ph.id}" alt={ph.name} />
    {#if boxes}
      {#each fcs as f (f.idx)}
        <div class="fb e{f.eyes_flag}" class:blur={f.blur_flag === 1}
          style="left:{f.box[0] * 100}%;top:{f.box[1] * 100}%;width:{f.box[2] * 100}%;height:{f.box[3] * 100}%;border-width:{2 / z.s}px"></div>
      {/each}
    {/if}
  </div>
{/snippet}

{#if preview && current}
  <div class="overlay" onclick={() => (preview = false)} role="presentation">
    <div class="stage" bind:clientWidth={stageW} bind:clientHeight={stageH}>
      {#if pinned && pinned.id !== current.id}
        <div class="half" style="left:0;width:50%">{@render pane(pinned, stageW / 2, stageH, false)}</div>
        <div class="half" style="left:50%;width:50%">{@render pane(current, stageW / 2, stageH, false)}</div>
      {:else}
        <div class="half" style="left:0;width:100%">{@render pane(current, stageW, stageH, showBoxes)}</div>
      {/if}
    </div>
    {#each [-2, -1, 1, 2] as d}
      {#if items[fi + d]}<link rel="prefetch" as="image" href="/api/preview/{items[fi + d].id}" />{/if}
    {/each}
    {#if frames.length}
      <div class="strip" onclick={(e) => e.stopPropagation()} role="presentation">
        {#each frames as f (f.id)}
          <button class:cur={f.id === current.id} class:pinned={f.id === pin} onclick={() => goto(items.indexOf(f))}>
            <img src="/api/thumb/{f.id}" alt={f.name} />
            <span class="ic">
              {#if f.flag_eyes === 2}<i class="r">👁</i>{:else if f.flag_eyes === 1}<i class="y">👁</i>{/if}
              {#if f.flag_blur}<i class="b">🔍</i>{/if}
              {#if f.suggested}<i class="s">★</i>{/if}
            </span>
            <small>{stars(f.rating)}</small>
          </button>
        {/each}
      </div>
    {/if}
    <div class="cap">
      {current.name}{#if current.raw} · <b class="rw">{current.raw === 2 ? 'RAW+JPG' : 'RAW'}</b>{/if} · {stars(current.rating) || 'unrated'}
      {#if frames.length} · frame {fi - curCard.start + 1}/{curCard.n}{/if}
      {#if current.suggested} · <b class="sg">★ suggested</b>{/if}
      {#if eyeNote(current)} · <b class="er">{eyeNote(current)}</b>{/if}
      {#if current.flag_blur} · <b class="er">blurry face</b>{/if}
      {#if zoomTrack != null} · zoom (F){/if}
      {#if pinned && pinned.id !== current.id} · comparing with {pinned.name}{/if}
    </div>
  </div>
{/if}

<style>
  :global(html, body) { height: 100%; }
  :global(#app) { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  :global(body) { margin: 0; font-family: system-ui, sans-serif; background: #15171a; color: #e6e6e6; display: flex; flex-direction: column; overflow: hidden; }
  header { display: flex; flex-wrap: wrap; gap: 12px; align-items: center; padding: 8px 12px; background: #1b1e22; }
  form { display: flex; gap: 6px; }
  input { padding: 5px 8px; background: #1f2227; color: inherit; border: 1px solid #3a3f47; border-radius: 4px; }
  button { padding: 5px 12px; }
  .link { background: none; border: none; color: #7db7ff; cursor: pointer; text-decoration: underline; padding: 0; }
  .tog { font-size: 12px; padding: 3px 10px; background: #23262b; color: #9aa3ad; border: 1px solid #3a3f47; border-radius: 10px; cursor: pointer; }
  .tog.on { color: #e6e6e6; border-color: #4c9aff; }
  .bar { height: 6px; background: #2a2e34; }
  .fill { height: 100%; background: #4c9aff; transition: width 0.1s; }
  .meta { color: #9aa3ad; font-size: 13px; }
  .status { margin: 4px 12px; }
  .err { color: #ff7b72; }
  .viewport { flex: 1; min-height: 0; overflow-y: auto; position: relative; }
  .spacer { position: relative; }
  .rows { position: absolute; left: 0; right: 0; display: grid; }
  figure { margin: 0; padding: 3px; box-sizing: border-box; cursor: pointer; overflow: hidden; position: relative; }
  figure.ser { box-shadow: inset 4px 0 0 hsl(var(--h) 70% 55%); padding-left: 7px; }
  figure.sel { outline: 2px solid #4c9aff; outline-offset: -2px; background: #1d2530; }
  figure.rej img { opacity: 0.35; }
  img, .ph { width: 100%; aspect-ratio: 4 / 3; object-fit: cover; background: #23262b; border-radius: 3px; display: block; }
  .ph { display: grid; place-items: center; color: #6b7480; }
  .badge { position: absolute; top: 8px; right: 8px; background: rgba(0, 0, 0, 0.7); color: #fff; font-size: 12px; padding: 1px 7px; border-radius: 9px; }
  .rawtag { position: absolute; left: 4px; top: 4px; font-size: 10px; font-weight: 600; letter-spacing: .03em; padding: 1px 5px; border-radius: 3px; background: rgba(20, 24, 30, .82); color: #8fd1ff; border: 1px solid #3d6a8c; pointer-events: none; }
  .cap b.rw { color: #8fd1ff; font-weight: 600; }
  figcaption { display: flex; justify-content: space-between; font-size: 11px; color: #9aa3ad; height: 18px; line-height: 18px; }
  figcaption span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  figcaption b { color: #ffc34d; font-weight: normal; }
  figcaption b.r { color: #ff7b72; }
  .overlay { position: fixed; inset: 0; background: rgba(8, 9, 11, 0.96); display: flex; flex-direction: column; z-index: 10; }
  .stage { flex: 1; min-height: 0; position: relative; }
  .half { position: absolute; top: 0; bottom: 0; overflow: hidden; }
  .zw { position: absolute; transform-origin: 0 0; }
  .zw img { width: 100%; height: 100%; aspect-ratio: auto; object-fit: fill; background: none; border-radius: 0; display: block; }
  .fb { position: absolute; box-sizing: border-box; border: 2px solid; pointer-events: none; }
  .fb.e0 { border-color: #3fb950; } .fb.e1 { border-color: #e3b341; } .fb.e2 { border-color: #ff7b72; } .fb.e3 { border-color: #8b949e; }
  .fb.blur { border-style: dashed; }
  .modal { align-items: center; justify-content: center; }
  .dlg { background: #161b22; border: 1px solid #30363d; border-radius: 8px; padding: 16px 20px; min-width: 340px; display: flex; flex-direction: column; gap: 8px; }
  .dlg h3 { margin: 0 0 4px; } .dlg p { margin: 0; } .hint { color: #8b949e; font-size: 12px; } .ok { color: #3fb950; }
  .dlg hr { width: 100%; border: 0; border-top: 1px solid #30363d; margin: 4px 0; }
  .helpbtn { margin-left: auto; }
  .help { position: fixed; right: 12px; top: 52px; width: 330px; max-height: calc(100vh - 70px); overflow: auto; z-index: 15; background: #161b22; border: 1px solid #30363d; border-radius: 8px; padding: 12px 16px; font-size: 13px; box-shadow: 0 8px 30px rgba(0, 0, 0, 0.5); }
  .help h3 { margin: 0 0 6px; } .help h4 { margin: 10px 0 4px; color: #9aa3ad; font-size: 12px; text-transform: uppercase; }
  .help p { margin: 4px 0; } .help .x { position: absolute; right: 8px; top: 4px; background: none; border: none; color: #9aa3ad; font-size: 20px; cursor: pointer; }
  .help dl { display: grid; grid-template-columns: 92px 1fr; gap: 3px 8px; margin: 0; } .help dt { font-weight: 600; } .help dd { margin: 0; }
  .help code { background: #0d1117; padding: 0 4px; border-radius: 3px; }
  .help dt.r { color: #ff7b72; } .help dt.b { color: #7db7ff; } .help dt.s { color: #3fb950; } .help dt.w { color: #8fd1ff; }
  .front { z-index: 20; }
  .browse { width: 520px; max-height: 80vh; }
  .browse .cur { color: #9aa3ad; word-break: break-all; font-size: 13px; }
  .bnav { display: flex; gap: 8px; align-items: center; }
  .blist { list-style: none; margin: 0; padding: 0; overflow: auto; max-height: 50vh; border: 1px solid #30363d; border-radius: 6px; }
  .blist li button { width: 100%; text-align: left; background: none; border: none; color: #e6edf3; padding: 5px 10px; cursor: pointer; }
  .blist li button:hover { background: #1f2630; } .blist li.hint { padding: 6px 10px; }
  .dest { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: #9aa3ad; }
  .dest label { display: flex; flex-direction: column; gap: 2px; } .dest input { width: 100%; box-sizing: border-box; }
  .dest .row { display: flex; gap: 6px; } .dest .row input { flex: 1; }
  .flags { position: absolute; left: 8px; top: 8px; display: flex; gap: 4px; font-size: 12px; }
  .flags i, .ic i { font-style: normal; background: rgba(0, 0, 0, 0.7); padding: 1px 5px; border-radius: 9px; }
  i.r { color: #ff7b72; } i.y { color: #e3b341; } i.b { color: #7db7ff; } i.s { color: #3fb950; }
  .ic { position: absolute; left: 2px; top: 2px; display: flex; gap: 2px; font-size: 10px; }
  .sg { color: #3fb950; font-weight: normal; } .er { color: #ff7b72; font-weight: normal; }
  .strip { display: flex; gap: 6px; justify-content: center; padding: 8px 8px 34px; overflow-x: auto; }
  .strip button { background: #1b1e22; border: 2px solid transparent; border-radius: 4px; padding: 0; cursor: pointer; position: relative; flex: none; }
  .strip button.cur { border-color: #4c9aff; }
  .strip button.pinned { border-color: #ffc34d; }
  .strip img { width: 84px; height: 63px; aspect-ratio: auto; border-radius: 2px; }
  .strip small { position: absolute; bottom: 1px; right: 3px; font-size: 10px; color: #ffc34d; text-shadow: 0 0 3px #000; }
  .cap { position: fixed; bottom: 6px; left: 50%; transform: translateX(-50%); background: rgba(0, 0, 0, 0.65); padding: 3px 12px; border-radius: 12px; font-size: 13px; white-space: nowrap; }
</style>
