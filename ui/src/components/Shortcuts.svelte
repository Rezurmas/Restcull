<script>
  // The keyboard shortcuts, grouped by what they act on. Shown in the help panel (?) and in Settings > Shortcuts.
  import { i18n } from '../lib/i18n.svelte.js';
</script>

{#if i18n.lang === 'pl'}
  <h4>Oceny</h4>
  <dl>
    <dt><kbd>1</kbd>–<kbd>5</kbd></dt><dd>gwiazdki (ten sam klawisz ponownie zdejmuje)</dd>
    <dt><kbd>0</kbd></dt><dd>zdejmij gwiazdki</dd>
    <dt><kbd>X</kbd></dt><dd>odrzuć</dd>
    <dt><kbd>P</kbd></dt><dd>wybierz (zostaw)</dd>
    <dt><kbd>U</kbd></dt><dd>zdejmij wybór i odrzucenie</dd>
    <dt><kbd>6</kbd>–<kbd>9</kbd></dt><dd>etykieta czerwona, żółta, zielona, niebieska</dd>
    <dt><kbd>S</kbd></dt><dd>zostaw tę klatkę, odrzuć nierozstrzygnięte pozostałe z serii</dd>
    <dt><kbd>Ctrl</kbd>+<kbd>Z</kbd></dt><dd>cofnij; <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> ponów</dd>
  </dl>
  <h4>Zaznaczanie i ruch</h4>
  <dl>
    <dt>strzałki</dt><dd>ruch; z <kbd>Shift</kbd> zaznacza zakres</dd>
    <dt>klik</dt><dd><kbd>Ctrl</kbd>+klik dodaje, <kbd>Shift</kbd>+klik zaznacza zakres</dd>
    <dt>prawy klik</dt><dd>menu zdjęcia: ocena, wybór, etykieta, porównanie</dd>
    <dt><kbd>Ctrl</kbd>+<kbd>A</kbd></dt><dd>zaznacz wszystkie widoczne; <kbd>Esc</kbd> czyści</dd>
    <dt><kbd>Enter</kbd></dt><dd>otwórz / zamknij duży podgląd</dd>
    <dt><kbd>G</kbd></dt><dd>serie zwinięte / rozwinięte</dd>
    <dt><kbd>N</kbd> / <kbd>Shift</kbd>+<kbd>N</kbd></dt><dd>następna / poprzednia seria</dd>
  </dl>
  <h4>W dużym podglądzie</h4>
  <dl>
    <dt>← →</dt><dd>poprzednie / następne zdjęcie</dd>
    <dt><kbd>C</kbd></dt><dd>przypnij zdjęcie i porównuj do 4 obok siebie (przy Z widoki ruszają się razem)</dd>
    <dt><kbd>F</kbd></dt><dd>przybliż twarz (ponownie: następna twarz)</dd>
    <dt><kbd>Z</kbd></dt><dd>widok 100 %: przeciągnij, by przesuwać, kółko przybliża, dwuklik wraca</dd>
    <dt><kbd>I</kbd></dt><dd>inspektor: dane aparatu (EXIF) i histogram z prześwietleniami</dd>
    <dt><kbd>B</kbd></dt><dd>ramki twarzy włącz / wyłącz</dd>
    <dt><kbd>K</kbd></dt><dd>kompozycja: linie podziału, wykryte zasady i krzywy horyzont</dd>
  </dl>
  <h4>Okno</h4>
  <dl>
    <dt><kbd>Ctrl</kbd>+<kbd>B</kbd></dt><dd>panel filtrów pokaż / ukryj</dd>
    <dt><kbd>−</kbd> / <kbd>=</kbd></dt><dd>mniejsze / większe miniatury</dd>
    <dt><kbd>Ctrl</kbd>+<kbd>,</kbd></dt><dd>ustawienia</dd>
    <dt><kbd>?</kbd></dt><dd>pomoc i skróty</dd>
  </dl>
{:else}
  <h4>Marks</h4>
  <dl>
    <dt><kbd>1</kbd>–<kbd>5</kbd></dt><dd>stars (same key again removes them)</dd>
    <dt><kbd>0</kbd></dt><dd>clear the stars</dd>
    <dt><kbd>X</kbd></dt><dd>reject</dd>
    <dt><kbd>P</kbd></dt><dd>pick (keep)</dd>
    <dt><kbd>U</kbd></dt><dd>remove pick and reject</dd>
    <dt><kbd>6</kbd>–<kbd>9</kbd></dt><dd>label red, yellow, green, blue</dd>
    <dt><kbd>S</kbd></dt><dd>keep this frame, reject the undecided rest of its series</dd>
    <dt><kbd>Ctrl</kbd>+<kbd>Z</kbd></dt><dd>undo; <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> redo</dd>
  </dl>
  <h4>Selecting and moving</h4>
  <dl>
    <dt>arrows</dt><dd>move; with <kbd>Shift</kbd> selects a range</dd>
    <dt>click</dt><dd><kbd>Ctrl</kbd>+click adds, <kbd>Shift</kbd>+click selects a range</dd>
    <dt>right click</dt><dd>photo menu: rating, pick, label, compare</dd>
    <dt><kbd>Ctrl</kbd>+<kbd>A</kbd></dt><dd>select all shown; <kbd>Esc</kbd> clears</dd>
    <dt><kbd>Enter</kbd></dt><dd>open / close the large view</dd>
    <dt><kbd>G</kbd></dt><dd>series collapsed / expanded</dd>
    <dt><kbd>N</kbd> / <kbd>Shift</kbd>+<kbd>N</kbd></dt><dd>next / previous series</dd>
  </dl>
  <h4>In the large view</h4>
  <dl>
    <dt>← →</dt><dd>previous / next photo</dd>
    <dt><kbd>C</kbd></dt><dd>pin the photo and compare up to 4 side by side (with Z the views move together)</dd>
    <dt><kbd>F</kbd></dt><dd>zoom to a face (again: next face)</dd>
    <dt><kbd>Z</kbd></dt><dd>100 % view: drag to pan, wheel to zoom, double click to go back</dd>
    <dt><kbd>I</kbd></dt><dd>inspector: camera data (EXIF) and a histogram with clipped highlights</dd>
    <dt><kbd>B</kbd></dt><dd>face boxes on / off</dd>
    <dt><kbd>K</kbd></dt><dd>composition: guide lines, the rules found and a tilted horizon</dd>
  </dl>
  <h4>Window</h4>
  <dl>
    <dt><kbd>Ctrl</kbd>+<kbd>B</kbd></dt><dd>show / hide the filter panel</dd>
    <dt><kbd>−</kbd> / <kbd>=</kbd></dt><dd>smaller / larger thumbnails</dd>
    <dt><kbd>Ctrl</kbd>+<kbd>,</kbd></dt><dd>settings</dd>
    <dt><kbd>?</kbd></dt><dd>help and shortcuts</dd>
  </dl>
{/if}

<style>
  h4 { margin: 14px 0 6px; color: var(--text); font-size: 13px; font-weight: 600; }
  h4:first-child { margin-top: 2px; }
  dl { display: grid; grid-template-columns: 112px 1fr; gap: 5px 10px; margin: 0; }
  dt { white-space: nowrap; color: var(--text-dim); } dd { margin: 0; color: var(--text-dim); }
</style>
