<script>
  import { app } from '../lib/app.svelte.js';
  import { fly } from 'svelte/transition';
  import { kdur } from '../lib/motion.js';
  import Icon from './Icon.svelte';
  import Shortcuts from './Shortcuts.svelte';
  import { i18n, t } from '../lib/i18n.svelte.js';
</script>

<aside class="help" data-t="helppanel" transition:fly={{ x: 24, duration: kdur(200) }} aria-label={t('Help')}>
  <button class="x ghost" onclick={() => (app.helpOpen = false)} aria-label={t('Close')}><Icon name="close" size={14} /></button>
  {#if i18n.lang === 'pl'}
    <h3>Jak to działa</h3>
    <p>1. Otwórz folder: na ekranie startowym albo w menu folderu u góry (<b>Dodaj folder…</b>). Zdjęcia pojawiają się od razu, analiza twarzy dogania w tle (pasek na dole pokazuje postęp).</p>
    <p>2. Decyduj klawiaturą. Oceny zapisują się obok zdjęć w plikach <code>.xmp</code>; oryginały zostają nietknięte. Oceny i etykiety już zapisane w <code>.xmp</code> (Lightroom, darktable) są wczytywane przy pierwszym skanie.</p>
    <p>3. Panel po lewej filtruje (liczba przy każdej opcji mówi, ile zdjęć zostanie). <b>Propozycje…</b> porządkują nierozstrzygnięte; <b>Eksport…</b> przenosi odrzucone i kopiuje najlepsze (nic nie jest usuwane).</p>
  {:else}
    <h3>How it works</h3>
    <p>1. Open a folder: on the start screen or from the folder menu at the top (<b>Add a folder…</b>). Photos appear right away, face analysis catches up in the background (the bar at the bottom shows how far).</p>
    <p>2. Decide with the keyboard. Marks are saved next to the photos in <code>.xmp</code> files; originals stay untouched. Ratings and labels already in <code>.xmp</code> files (Lightroom, darktable) are read on the first scan.</p>
    <p>3. The panel on the left filters (the number next to each option says how many photos remain). <b>Suggestions…</b> sorts the undecided; <b>Export…</b> moves the rejected and copies the best (nothing is deleted).</p>
  {/if}
  <Shortcuts />
  <h4>{t('Badges')}</h4>
  <dl>
    <dt class="bad"><Icon name="eyeClosed" /></dt><dd>{t('closed eyes (grey: possibly)')}</dd>
    <dt class="bad"><Icon name="blur" /></dt><dd>{t('blurry face')}</dd>
    <dt class="soft"><Icon name="motion" /> <Icon name="sun" /></dt><dd>{t('soft or shaken; over- or under-exposed')}</dd>
    <dt class="ok"><Icon name="flag" fill /></dt><dd>{t('picked: circled')}</dd>
    <dt class="bad"><Icon name="x" /></dt><dd>{t('rejected: crossed out')}</dd>
    <dt class="raw">RAW</dt><dd>{t('RAW+JPG is a pair with the same name: marks, moving and copying apply to both')}</dd>
  </dl>
  <p class="hint"><kbd>?</kbd> {t('shows and hides this panel.')}</p>
</aside>

<style>
  .help { position: fixed; right: 12px; top: calc(var(--bar-h) + 8px); width: 360px; max-height: calc(100vh - var(--bar-h) - var(--status-h) - 24px); overflow: auto; z-index: 15; box-sizing: border-box;
    background: var(--bg-panel); border: 1px solid var(--line-strong); border-radius: var(--r-lg); padding: 14px 18px 16px; box-shadow: var(--shadow-pop); }
  h3 { margin: 0 0 6px; font-family: var(--font-display); font-size: 18px; font-weight: 600; }
  h4 { margin: 14px 0 6px; color: var(--text); font-size: 13px; font-weight: 600; }
  p { margin: 5px 0; line-height: 1.45; color: var(--text-dim); }
  p b { color: var(--text); font-weight: 600; }
  .x { position: absolute; right: 8px; top: 8px; padding: 5px; }
  dl { display: grid; grid-template-columns: 112px 1fr; gap: 5px 10px; margin: 0; }
  dt { white-space: nowrap; display: inline-flex; gap: 4px; align-items: center; } dd { margin: 0; color: var(--text-dim); }
  code { background: var(--bg-sunken); padding: 0 4px; border-radius: 3px; font-family: var(--mono); font-size: 12px; }
  .bad { color: var(--bad); } .soft { color: var(--soft-flag); } .ok { color: var(--ok); } .raw { color: var(--soft-flag); font-weight: 600; font-size: 11px; }
  .hint { color: var(--text-faint); font-size: 12px; margin-top: 12px; }
</style>
