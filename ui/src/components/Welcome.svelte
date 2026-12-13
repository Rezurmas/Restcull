<script>
  // Start screen: shown while no folder is open. Where the photos are (path or Browse…), the folders scanned before,
  // and the three steps of a session. The contact sheet at the top is the only animation: it is marked once, on arrival.
  import { app } from '../lib/app.svelte.js';
  import { t, plural } from '../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  let { busy = false } = $props();
  let path = $state('');
  const name = (p) => p.split(/[\\/]/).filter(Boolean).pop() || p;
  const browse = () => (app.browse = { start: path, onPick: (p) => { path = p; app.startScan(p); } });
</script>

<section class="welcome" data-t="welcome">
  <svg class="sheet" viewBox="0 0 228 112" aria-hidden="true">
    {#each [0, 1, 2, 3, 4, 5, 6, 7] as i}
      <rect x={4 + (i % 4) * 56} y={4 + Math.floor(i / 4) * 54} width="50" height="38" rx="2" class:dimmed={i === 5} />
      <rect x={4 + (i % 4) * 56} y={45 + Math.floor(i / 4) * 54} width={18 + ((i * 7) % 20)} height="3" rx="1.5" class="cap" />
    {/each}
    <path class="ring" pathLength="1" d="M85 3c14-2 30 3 30 20 0 16-13 23-29 23-15 0-28-6-28-22C58 9 70 2 89 4" />
    <path class="x1" pathLength="1" d="M66 63c10 8 22 18 34 29" />
    <path class="x2" pathLength="1" d="M100 62c-11 9-22 19-33 30" />
  </svg>

  <h2>{t('Open a folder of photos')}</h2>
  <p class="lead">{t('Restcull finds the bursts, flags closed eyes, blur and bad exposure, and you decide with the keyboard. Originals are never changed.')}</p>

  <form onsubmit={(e) => { e.preventDefault(); app.startScan(path); }}>
    <label class="field"><Icon name="folder" />
      <input bind:value={path} placeholder={t('Path to the photo folder')} aria-label={t('Photo folder')} data-t="path" /></label>
    <button type="button" data-t="browse" onclick={browse}>{t('Browse…')}</button>
    <button class="primary" disabled={busy || !path.trim()} data-t="scan">{t('Scan')}</button>
  </form>

  {#if app.dirs.length}
    <h3>{t('Continue with')}</h3>
    <ul class="recent">
      {#each [...app.dirs].reverse() as d (d.id)}
        <li><button onclick={() => app.loadPhotos(d.id)} title={d.path}>
          <Icon name="folder" /> <b>{name(d.path)}</b>
          <span class="path">{d.path}</span>
          <span class="dim">{d.photos} {plural(d.photos, t('photo'), t('photos (2-4)'), t('photos'))}</span>
          <span class="go"><Icon name="chevron" size={12} /></span></button></li>
      {/each}
    </ul>
  {/if}

  <h3>{t('How a session goes')}</h3>
  <ol>
    <li><span class="num">1</span><span>{t('Scan a folder. Photos appear at once; the analysis catches up in the background.')}</span></li>
    <li><span class="num">2</span><span>{t('Press 1–5 to rate, X to reject, P to pick. Arrows move. Marks are saved next to the photos in .xmp files.')}</span></li>
    <li><span class="num">3</span><span>{t('Use Suggestions… to sort what is left, then Export… to move the rejected and copy the best. Nothing is deleted.')}</span></li>
  </ol>
  <p class="hint"><kbd>?</kbd> {t('shows all the shortcuts.')}</p>
</section>

<style>
  .welcome { flex: 1; overflow: auto; width: 100%; box-sizing: border-box; padding: 7vh max(20px, calc(50% - 300px)) 40px; color: var(--text-dim); line-height: 1.5; }
  .sheet { width: 228px; height: 112px; display: block; margin: 0 0 18px -4px; overflow: visible; }
  .sheet rect { fill: var(--bg-control); stroke: var(--line-strong); stroke-width: 1; }
  .sheet rect.dimmed { fill: var(--bg-sunken); }
  .sheet rect.cap { fill: var(--bg-active); stroke: none; }
  .sheet path { fill: none; stroke-linecap: round; stroke-linejoin: round; stroke-dasharray: 1; }
  .ring { stroke: var(--ok); stroke-width: 2.5; animation: draw var(--t-intro-ring) var(--ease-out) var(--t-intro-ring-at) backwards; }
  .x1, .x2 { stroke: var(--bad); stroke-width: 3; }
  .x1 { animation: draw var(--t-intro-x) var(--ease-out) var(--t-intro-x1-at) backwards; }
  .x2 { animation: draw var(--t-intro-x) var(--ease-out) var(--t-intro-x2-at) backwards; }
  @keyframes draw { from { stroke-dashoffset: 1; } to { stroke-dashoffset: 0; } }

  h2 { color: var(--text); margin: 0 0 6px; font-family: var(--font-display); font-size: 24px; font-weight: 600; letter-spacing: -0.005em; }
  h3 { margin: 28px 0 8px; color: var(--text); font-size: 13px; font-weight: 600; }
  .lead { margin: 0 0 20px; max-width: 60ch; }

  form { display: flex; gap: 8px; }
  .field { flex: 1; display: flex; align-items: center; gap: 8px; padding: 0 10px; height: 34px; border-radius: var(--r-md); color: var(--text-faint);
    background: var(--bg-sunken); border: 1px solid var(--line-strong); transition: border-color var(--t-instant), box-shadow var(--t-fast); }
  .field:hover { border-color: #555555; }
  .field:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .field input { flex: 1; border: 0; background: transparent; padding: 0; }
  form button { height: 34px; padding: 0 14px; }

  .recent { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
  .recent button { width: 100%; justify-content: flex-start; gap: 10px; text-align: left; border-color: transparent; background: transparent; padding: 7px 10px; }
  .recent button:hover:not(:disabled) { background: var(--bg-raised); border-color: var(--line); }
  .recent b { color: var(--text); font-weight: 600; white-space: nowrap; }
  .path { flex: 1; min-width: 0; color: var(--text-faint); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dim { color: var(--text-faint); white-space: nowrap; }
  .go { color: var(--text-faint); display: inline-flex; transition: transform var(--t-fast) var(--ease-std), color var(--t-fast); }
  .recent button:hover .go { transform: translateX(3px); color: var(--accent); }

  ol { list-style: none; margin: 0; padding: 0; display: grid; gap: 10px; }
  li { display: flex; gap: 12px; align-items: flex-start; }
  .num { flex: none; width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; font-size: 11px; font-weight: 600;
    color: var(--text-dim); border: 1px solid var(--line-strong); margin-top: 1px; }
  .hint { color: var(--text-faint); font-size: 12px; margin-top: 22px; }
</style>
