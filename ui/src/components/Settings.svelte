<script>
  // Settings (Ctrl+,): everything that changes how Restcull looks and behaves, in four tabs. Changes apply at once and are
  // remembered in this browser; flag sensitivity is kept by the server, so it holds for every folder.
  import { app, THUMB } from '../lib/app.svelte.js';
  import { LEVELS } from '../lib/flags.js';
  import { t, i18n } from '../lib/i18n.svelte.js';
  import { rise } from '../lib/motion.js';
  import Modal from './Modal.svelte';
  import Tabs from './Tabs.svelte';
  import Shortcuts from './Shortcuts.svelte';

  const TABS = $derived([
    { key: 'general', label: t('General') },
    { key: 'view', label: t('View') },
    { key: 'analysis', label: t('Analysis') },
    { key: 'keys', label: t('Shortcuts') },
  ]);
  const SURR = [
    { key: 'dark', name: 'Dark', hex: '#121212', hint: 'Black surround: photos look brighter and more contrasty than they are' },
    { key: 'dim', name: 'Dimmed', hex: '#1e1e1e', hint: 'The same grey as the program' },
    { key: 'gray', name: '18% grey', hex: '#777777', hint: 'The reference grey of photo labs: judges brightness and colour best' },
  ];
  const close = () => (app.settingsOpen = false);
</script>

{#snippet sw(on, label, hint, toggle, tkey)}
  <button class="sw" role="switch" aria-checked={on} onclick={toggle} data-t={tkey}>
    <span class="txt"><span class="lbl">{label}</span>{#if hint}<span class="hint">{hint}</span>{/if}</span>
    <span class="track"><span class="knob"></span></span>
  </button>
{/snippet}

<Modal title={t('Settings')} onclose={close} width={640}>
  <Tabs tabs={TABS} bind:active={app.settingsTab} id="set" />
  <div class="panel" role="tabpanel" id="set-p-{app.settingsTab}" aria-labelledby="set-t-{app.settingsTab}" data-t="settings-panel">
    {#key app.settingsTab}
      <div class="pane" in:rise={{ y: 4, duration: 200 }}>
        {#if app.settingsTab === 'general'}
          <fieldset>
            <legend>{t('Language')}</legend>
            <div class="choices">
              {#each [['en', 'English'], ['pl', 'Polski']] as [k, n]}
                <label class="choice" class:on={i18n.lang === k}><input type="radio" name="lang" checked={i18n.lang === k} onchange={() => i18n.set(k)} />{n}</label>
              {/each}
            </div>
          </fieldset>
          {@render sw(app.autoAdvance, t('Auto-advance'), t('After rating a photo, move to the next one'), () => app.setPref('autoAdvance', !app.autoAdvance), 'set-advance')}
        {:else if app.settingsTab === 'view'}
          <fieldset>
            <legend>{t('Surround in the large view')}</legend>
            <p class="hint">{t('What you see around a photo changes how bright it looks. Judge exposure on grey.')}</p>
            <div class="surr">
              {#each SURR as s (s.key)}
                <label class="card" class:on={app.surround === s.key} title={t(s.hint)}>
                  <input type="radio" name="surr" checked={app.surround === s.key} onchange={() => app.setPref('surround', s.key)} data-t={'surr-' + s.key} />
                  <span class="swatch" style="--s:{s.hex}"><span class="photo"></span></span>
                  <span>{t(s.name)}</span>
                </label>
              {/each}
            </div>
          </fieldset>
          <fieldset>
            <legend>{t('Thumbnail size')}</legend>
            <div class="range">
              <input type="range" min={THUMB.min} max={THUMB.max} step="10" value={app.thumb} oninput={(e) => app.setPref('thumb', e.currentTarget.value)} aria-label={t('Thumbnail size')} />
              <span class="val">{app.thumb} px</span>
            </div>
          </fieldset>
          {@render sw(app.showBoxes, t('Face boxes'), t('Frames around the faces found, in the large view (B)'), () => (app.showBoxes = !app.showBoxes), 'set-boxes')}
          {@render sw(app.showCompo, t('Composition'), t('Guide lines, the composition rules the model sees and a tilted horizon note, in the large view (K)'), () => app.setPref('showCompo', !app.showCompo), 'set-compo')}
          {@render sw(app.reduceMotion, t('Reduce motion'), t('Turns off animations. The system setting does the same.'), () => app.setPref('reduceMotion', !app.reduceMotion), 'set-motion')}
          {@render sw(app.quickCull, t('Quick culling'), t('No animation on ratings, picks and rejections made with the keys: the finished mark appears at once. A quick series of keys skips the animation anyway.'), () => app.setPref('quickCull', !app.quickCull), 'set-quick')}
        {:else if app.settingsTab === 'analysis'}
          <fieldset>
            <legend>{t('How strict the flags are')}</legend>
            <p class="hint">{t('How strict the eye, blur, softness and exposure flags are. Changing it recalculates the flags from stored measurements; nothing is analysed again.')}</p>
            <div class="levels">
              {#each LEVELS as l (l.key)}
                <label class="choice wide" class:on={app.sensitivity === l.key}>
                  <input type="radio" name="sens" checked={app.sensitivity === l.key} onchange={() => app.setSensitivity(l.key)} />
                  <span><b>{t(l.name)}</b> <span class="hint">{t(l.hint)}</span></span>
                </label>
              {/each}
            </div>
          </fieldset>
        {:else}
          <div class="keys"><Shortcuts /></div>
        {/if}
      </div>
    {/key}
  </div>
</Modal>

<style>
  .panel { min-height: 330px; }
  .pane { display: flex; flex-direction: column; gap: 14px; padding-top: 12px; }
  fieldset { border: 0; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  legend { padding: 0; margin-bottom: 8px; font-weight: 600; color: var(--text); }
  .hint { color: var(--text-faint); font-size: 12px; margin: 0; }

  .choices { display: flex; gap: 8px; }
  .levels { display: grid; gap: 6px; }
  .choice { display: flex; align-items: center; gap: 8px; padding: 7px 12px; border: 1px solid var(--line-strong); border-radius: var(--r-md); cursor: pointer;
    color: var(--text-dim); transition: border-color var(--t-fast), background-color var(--t-fast), color var(--t-fast); }
  .choice:hover { background: var(--bg-hover); color: var(--text); }
  .choice.on { border-color: var(--accent-line); background: var(--accent-soft); color: var(--text); }
  .choice.wide b { font-weight: 600; margin-right: 6px; }

  .surr { display: flex; gap: 10px; }
  .card { display: flex; flex-direction: column; align-items: center; gap: 6px; cursor: pointer; color: var(--text-dim); padding: 6px; border-radius: var(--r-md);
    border: 1px solid transparent; transition: border-color var(--t-fast), color var(--t-fast); }
  .card input { position: absolute; opacity: 0; pointer-events: none; }
  .card:hover { color: var(--text); }
  .swatch { transition: transform var(--t-fast) var(--ease-out); }
  .card:hover .swatch { transform: translateY(-2px); }
  .card.on { border-color: var(--accent-line); color: var(--text); }
  .card:has(input:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  .swatch { width: 116px; height: 72px; border-radius: var(--r-sm); background: var(--s); display: grid; place-items: center; box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.08); }
  /* a stand-in photo: the same mid-tones on every surround show the effect */
  .photo { width: 58%; height: 62%; border-radius: 2px; background: linear-gradient(160deg, #8a7a66 0%, #5d6b74 55%, #3e4a3f 100%); }

  .range { display: flex; align-items: center; gap: 12px; }
  .range input { width: 260px; padding: 0; border: 0; background: transparent; }
  .val { color: var(--text-dim); min-width: 6ch; }

  .sw { width: 100%; border: 0; background: transparent; padding: 8px 0; justify-content: space-between; gap: 16px; text-align: left; border-radius: 0;
    border-top: 1px solid var(--line); }
  .sw:hover:not(:disabled) { background: transparent; }
  .sw:active:not(:disabled) { transform: none; }
  .txt { display: flex; flex-direction: column; gap: 2px; }
  .lbl { color: var(--text); }
  .track { width: 34px; height: 18px; border-radius: 9px; background: var(--bg-active); box-shadow: inset 0 0 0 1px var(--line-strong); position: relative; flex: none;
    transition: background-color var(--t-fast) var(--ease-std); }
  .knob { position: absolute; top: 3px; left: 3px; width: 12px; height: 12px; border-radius: 50%; background: var(--text-dim);
    transition: transform var(--t-med) var(--ease-spring), background-color var(--t-fast); }
  .sw[aria-checked="true"] .track { background: var(--accent); box-shadow: none; }
  .sw[aria-checked="true"] .knob { transform: translateX(16px); background: var(--accent-ink); }
  /* the knob is pressed (pointer only: :active also fires for Space, but 100 ms is quick enough there) */
  .sw:active:not(:disabled) .knob { transform: scaleX(1.25); transform-origin: 0 50%; transition-duration: var(--t-instant); transition-timing-function: var(--ease-out); }
  .sw[aria-checked="true"]:active:not(:disabled) .knob { transform: translateX(14px) scaleX(1.25); transform-origin: 100% 50%; }

  .keys { max-height: 52vh; overflow: auto; padding-right: 6px; }
</style>
