<script>
  // Inspector (key I): EXIF of the current photo and a histogram (RGB and luma) with the share of clipped
  // highlights and crushed shadows. The histogram is counted in the browser from the 2048 px preview.
  import { app } from '../lib/app.svelte.js';
  import { t } from '../lib/i18n.svelte.js';
  import { fly } from 'svelte/transition';
  import { kdur } from '../lib/motion.js';

  let { ph } = $props();

  const FIELDS = [
    ['camera', 'Camera'], ['lens', 'Lens'], ['focal', 'Focal length'], ['aperture', 'Aperture'], ['exposure', 'Shutter'],
    ['iso', 'ISO'], ['bias', 'Exposure bias'], ['program', 'Mode'], ['metering', 'Metering'], ['white_balance', 'White balance'],
    ['flash', 'Flash'], ['date', 'Taken'],
  ];
  const info = $derived(app.info[ph.id] ?? null);
  const rows = $derived(info ? FIELDS.filter(([k]) => info[k]).map(([k, n]) => [k, n, info[k]]) : []);
  $effect(() => { app.ensureInfo(ph.id); });

  let canvas = $state();
  let hist = $state(null); // { r, g, b, l: Uint32Array(256), clipHi, clipLo, n }
  let histErr = $state(false);
  let token = 0;

  $effect(() => {
    const id = ph.id;
    const mine = ++token;
    hist = null; histErr = false;
    const img = new Image();
    img.onerror = () => { if (mine === token) histErr = true; };
    img.onload = () => {
      if (mine !== token || !img.naturalWidth || !img.naturalHeight) return;
      try {
      const w = 256, h = Math.max(1, Math.round((256 * img.naturalHeight) / img.naturalWidth));
      const c = new OffscreenCanvas(w, h);
      const g = c.getContext('2d', { willReadFrequently: true });
      g.drawImage(img, 0, 0, w, h);
      const d = g.getImageData(0, 0, w, h).data;
      const r = new Uint32Array(256), gr = new Uint32Array(256), b = new Uint32Array(256), l = new Uint32Array(256);
      let hi = 0, lo = 0;
      const n = w * h;
      for (let i = 0; i < d.length; i += 4) {
        r[d[i]]++; gr[d[i + 1]]++; b[d[i + 2]]++;
        const y = Math.round(0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2]);
        l[y]++;
        if (d[i] >= 250 && d[i + 1] >= 250 && d[i + 2] >= 250) hi++;
        if (y <= 5) lo++;
      }
      hist = { r, g: gr, b, l, clipHi: hi / n, clipLo: lo / n, n };
      } catch { histErr = true; } // no OffscreenCanvas, or the pixels cannot be read: say so instead of waiting for ever
    };
    img.src = `/api/preview/${id}`;
    return () => { token++; img.onload = null; img.onerror = null; img.src = ''; };
  });

  $effect(() => {
    if (!canvas) return;
    const g = canvas.getContext('2d');
    const W = canvas.width, H = canvas.height;
    g.clearRect(0, 0, W, H);
    if (!hist) return;
    // square-root scale: a big peak (a white wall) does not flatten the rest
    const f = (v) => Math.sqrt(v);
    const peak = Math.max(...[hist.r, hist.g, hist.b, hist.l].map((a) => Math.max(...Array.from(a, f))));
    g.globalCompositeOperation = 'lighter';
    for (const [arr, col] of [[hist.r, 'rgba(255,70,70,.8)'], [hist.g, 'rgba(70,220,100,.8)'], [hist.b, 'rgba(80,130,255,.8)']]) {
      g.fillStyle = col;
      for (let i = 0; i < 256; i++) {
        const h = (f(arr[i]) / peak) * (H - 2);
        g.fillRect(i * (W / 256), H - h, Math.ceil(W / 256), h);
      }
    }
    g.globalCompositeOperation = 'source-over';
    g.strokeStyle = 'rgba(255,255,255,.85)';
    g.lineWidth = 1.2;
    g.beginPath();
    for (let i = 0; i < 256; i++) {
      const x = (i + 0.5) * (W / 256), y = H - (f(hist.l[i]) / peak) * (H - 2);
      i ? g.lineTo(x, y) : g.moveTo(x, y);
    }
    g.stroke();
  });

  const pct = (v) => (v < 0.0005 ? '0%' : v < 0.01 ? '<1%' : Math.round(v * 100) + '%');
</script>

<aside class="insp" data-t="inspector" transition:fly={{ x: 30, duration: kdur(200) }} onclick={(e) => e.stopPropagation()} onpointerdown={(e) => e.stopPropagation()} onwheel={(e) => e.stopPropagation()} role="presentation">
  <h4>{ph.name}</h4>
  <p class="dim">{ph.width} × {ph.height}{#if ph.raw} · {ph.raw === 2 ? 'RAW+JPG' : 'RAW'}{/if} · {(ph.size / 1e6).toFixed(1)} MB</p>

  <div class="hist" role="img" aria-label={hist ? t('Histogram. Highlights {a} clipped, shadows {b} crushed', { a: pct(hist.clipHi), b: pct(hist.clipLo) }) : t('Histogram')}>
    <canvas bind:this={canvas} width="256" height="90" aria-hidden="true"></canvas>
    {#if hist}
      <span class="clip hi" class:warn={hist.clipHi >= 0.01} data-t="cliphi" title={t('Pixels with all three channels at 250 or more (blown out)')}>{t('highlights')} {pct(hist.clipHi)}</span>
      <span class="clip lo" class:warn={hist.clipLo >= 0.05} data-t="cliplo" title={t('Pixels with luma at 5 or less')}>{t('shadows')} {pct(hist.clipLo)}</span>
    {:else}
      <span class="clip">{histErr ? t('histogram unavailable') : '…'}</span>
    {/if}
  </div>

  {#if info?._error}
    <p class="dim">{t('EXIF unavailable')}</p>
  {:else if !info || info._loading}
    <p class="dim">{t('reading EXIF…')}</p>
  {:else if !rows.length}
    <p class="dim">{t('no EXIF in this file')}</p>
  {:else}
    <dl>
      {#each rows as [k, n, v] (k)}<dt>{t(n)}</dt><dd data-t={'ex-' + n.toLowerCase().replace(/\s+/g, '')}>{v}</dd>{/each}
    </dl>
  {/if}
</aside>

<style>
  .insp { position: absolute; right: 12px; top: 48px; width: 270px; max-height: calc(100% - 70px); overflow: auto; z-index: 2; cursor: default;
    background: color-mix(in srgb, var(--bg-panel) 92%, transparent); backdrop-filter: blur(6px); border: 1px solid var(--line-strong); border-radius: var(--r-md);
    padding: 10px 12px; font-size: 12px; box-shadow: var(--shadow-pop); }
  h4 { margin: 0 0 2px; font-size: 13px; word-break: break-all; }
  .dim { color: var(--text-faint); margin: 2px 0 8px; }
  .hist { position: relative; margin: 6px 0 10px; background: var(--bg-sunken); border: 1px solid var(--line); border-radius: var(--r-sm); }
  canvas { width: 100%; height: 90px; display: block; }
  .clip { position: absolute; top: 3px; font-size: 10px; color: var(--text-faint); background: rgba(0, 0, 0, .55); padding: 1px 5px; border-radius: var(--r-pill); }
  .clip.lo { left: 4px; } .clip.hi { right: 4px; }
  .clip.warn { color: var(--bad); }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 3px 10px; margin: 0; }
  dt { color: var(--text-faint); white-space: nowrap; }
  dd { margin: 0; word-break: break-word; }
</style>
