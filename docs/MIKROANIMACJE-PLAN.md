# Restcull: plan mikroanimacji i ikon (żywy dokument)

Zasada pracy: ten plik rozszerzamy na bieżąco. Każdy nowy pomysł dopisujemy do sekcji "Backlog",
a po wdrożeniu przenosimy do "Zrobione". Data utworzenia: 2026-12-13.

## 1. Stan obecny (audyt kodu, `ui/`)

- Stack: Svelte 5 + Vite 8; backend Rust (axum). UI: `ui/src/App.svelte`, `components/*.svelte`, `lib/*`.
- Tokeny ruchu (`lib/theme.css`): `--t-instant` 83 ms, `--t-fast` 120, `--t-med` 200, `--t-slow` 260;
  easingi `--ease-out`, `--ease-std`, `--ease-exit`, `--ease-spring`.
- Reduced motion: media query + klasa `:root.reduce-motion` + `dur()` w `lib/motion.js` (zeruje czasy JS).
- Zasada z `motion.js`: animujemy tylko `transform` i `opacity`.
- Ikony: jedna komponenta `components/Icon.svelte`, inline SVG 24x24, obrys 2 px, round caps, ok. 33 ścieżek, domyślnie 14 px.
- Siatka (`Grid.svelte`): "ołówkowe" rysowanie (stroke-dashoffset) pierścienia przy Pick i przekreślenia przy Reject,
  `pop` sprężysty dla gwiazdek/etykiety/flagi, shimmer jako placeholder miniatury, efekty tylko dla `.fresh`.
- Przejścia Svelte: fade (Modal, QuickBar), fly (toast, Inspector, HelpPanel), slide (Sidebar), flip (toasty, pasek Loupe).
- Loupe: `growFrom` (wyrasta z kafelka), `glide` (rAF, cubicOut), `will-change: transform` w Pane i Zoom100.
- Tooltip (`lib/tip.js`): fade + 2 px, bez animacji przy przejściu między sąsiadami.

## 2. Backlog z audytu kodu

1. Ikony są statyczne: dodać reakcje zależne od znaczenia (gear obrót, refresh kręci się przy ładowaniu, undo/redo cofnięcie,
   chevron/down obrót zamiast podmiany, check rysowany jak tick w Sidebarze, star pop przy ocenie).
2. Ocena z klawiatury (1-5, X, P) daje słabe potwierdzenie: dodać sprężyste "uderzenie" gwiazdek w podpisie kafelka.
3. Czasy wpisane na sztywno (shimmer 1.4 s, spinner 0.9 s, Grid draw 220/170/110/60 ms, Welcome 420-1060 ms, motion.js 180/260/220)
   wynieść do tokenów w `theme.css`.
4. Transition po `width`: pasek postępu (Sidebar), `.line` (Tabs), `.thumbpos` (QuickBar) -> `transform: scaleX`. Pole wyszukiwania zostawić.
5. Trzy różne `pop` (Grid 0.4, Loupe 0.5, motion.js backOut): ujednolicić.
6. Brak feedbacku skrótów klawiszowych poza tooltipem: krótkie "mignięcie" przycisku po użyciu klawisza.
7. Do sprawdzenia: runner testów (w `node_modules/.vite` jest cache Vitest, a `package.json` nie ma skryptu test).

## 3. Badania zewnętrzne

Legenda: [P] = przeczytane w źródle podczas tej sesji, [M] = z pamięci, do zweryfikowania, [TODO] = jeszcze nie sprawdzone.

### 3.1 Zasady z wytycznych i praktyków

- [P] NN/g, "Executing UX Animations: Duration and Motion Characteristics" (nngroup.com/articles/animation-duration):
  100 ms to dolna granica widocznego ruchu: wygląda jak natychmiastowy skok, ale feedback jest zauważalny.
  Najczęściej używać ease-out (start szybki, wyhamowanie daje oku czas). Ease-in i ease-in-out ewentualnie dla elementów odchodzących.
  Im częściej użytkownik widzi animację, tym subtelniejsza i krótsza ma być. Szanować "reduce motion".
  Przełącznik Material (~100 ms) składa kilka efektów (ruch gałki, zmiana koloru, halo) w jeden krótki feedback.
- [P] NN/g, "The Role of Animation and Motion in UX": animacja ma służyć feedbackowi, zmianie stanu, nawigacji i sygnałom (signifiers). Ma być krótka, subtelna, nienatrętna.
- [P] IBM Carbon, Motion (carbondesignsystem.com/building-blocks/foundations/motion/overview):
  dwa style: productive (dla zadań) i expressive (rzadkie, ważne momenty). Expressive tylko okazjonalnie.
  Lista kontrolna: czy ruch ma cel, czy daje natychmiastowy feedback, czy mikrointerakcje używają `ease-out` na wejściu użytkownika
  i mieszczą się w stałych 90-120 ms. Osobna krzywa wyjścia (`exit-easing`) dla elementów znikających na stałe.
  Zawsze dawać statyczną alternatywę dla ruchu. Nasz `--ease-std` to dokładnie krzywa Carbon productive `cubic-bezier(0.2, 0, 0.38, 0.9)`.
- [P] Apple HIG, Motion (developer.apple.com/design/human-interface-guidelines/motion):
  dodawać ruch celowo, nie dla ozdoby; ruch ma być opcjonalny i nie może być jedynym nośnikiem ważnej informacji;
  feedback ma wzmacniać odczucie dotykowe.
- [P] Emil Kowalski, "Great Animations" (emilkowal.ski/ui/great-animations):
  "nigdy nie animuj akcji wywołanych klawiaturą" (powtarzane setki razy dziennie, animacja czyni je wolnymi i odklejonymi od ręki);
  Raycast nie ma animacji i to jest właściwe; animacje zwykle krócej niż 300 ms; animuj `transform` i `opacity`;
  CSS transitions są przerywalne (zmiana stanu w połowie ruchu zostaje płynna); przy reduced motion zamiast odbicia/skali zostaw samo przenikanie.
  Reguła z listy Vercel/Emil: "czy użytkownik zobaczy to 100+ razy dziennie? Nie animuj."
- [P] WCAG 2.2, SC 2.3.3 Animation from Interactions (AAA) i 2.2.2 Pause, Stop, Hide (A):
  niekonieczne animacje wywołane interakcją trzeba móc wyłączyć; animacje startujące same (shimmer, spinner, intro) podlegają 2.2.2.
  MDN/W3C: skalowanie i przesuwanie dużych obiektów to wyzwalacze zaburzeń przedsionkowych; zamiast tego rozpuszczanie (dissolve).
- [P] Dan Saffer, "Microinteractions": cztery części: trigger, rules, feedback, loops and modes. [M] książka O'Reilly 2013.
- [M] 12 zasad animacji Disneya (anticipation, squash and stretch, follow-through, slow in/out, secondary action...) w UI: Thomas & Calder 2001, Lasseter 1987.
- [M] Limity czasu odpowiedzi 0,1 s / 1 s / 10 s (Miller 1968, Card 1991, Nielsen 1993); próg Doherty'ego ok. 400 ms.

### 3.2 Badania naukowe (papers)

- [P] Bederson & Boltman, "Does Animation Help Users Build Mental Maps of Spatial Information?", IEEE InfoVis 1999, doi 10.1109/infvis.1999.801854.
  Animacja poprawiła uczenie się położeń w przestrzeni bez kary czasowej (animacje 1 s). Nie poprawiła nawigacji/przypominania,
  ale 75% badanych uznało, że pomogła zrozumieć relacje, a tylko 25% że spowolniła.
  Wniosek dla nas: animacja "wyrastania" Loupe z kafelka (growFrom) i płynne przewijanie mają uzasadnienie. To nie jest ozdoba, to mapa mentalna.
- [P] Heer & Robertson, "Animated Transitions in Statistical Data Graphics", IEEE TVCG 2007 (jheer.org/publications/2007-AnimatedTrans-InfoVis.pdf).
  Animowane przejścia istotnie poprawiają percepcję; transition ok. 1 s (testowano 1,25 s), dla małego ruchu da się szybciej.
  Wieloetapowe "staged" animacje okazały się zbyt złożone: lepiej minimalizować zbędny ruch niż robić "jedna rzecz naraz".
  Wniosek: grupowanie serii (G), filtrowanie i sortowanie animować jednym ruchem (FLIP), bez sekwencji kroków.
- [P] "Benefits of Animated Scrolling", Klein & Bederson, ok. CHI 2005 (cs.umd.edu/~bederson/images/pubs_pdfs/p1965-klein.pdf).
  Animowane przewijanie klawiszami strzałek skróciło czas zadania do 5,3% (300 ms, tekst) i do 24% (500 ms, symbole),
  a błędy czytania spadły do 54%; badani woleli animację. Wniosek: przewijanie siatki po strzałkach warto wygładzić (dziś `scrollTop` skacze).
- [P] "The effect of animated transitions in zooming interfaces", AVI 2008, doi 10.1145/1385569.1385642.
  Animowane zoomy: dwa razy szybsze wykonanie zadania przestrzennego i mniej błędów; krótkie animacje równie skuteczne jak długie.
  Wniosek: Loupe/Zoom100 trzymać krótkie (200-260 ms), nie wydłużać.
- [TODO przeczytać] Chevalier, Henry Riche, Plaisant, Chalbi, Hurter, "Animations 25 Years Later: New Roles and Opportunities", AVI 2016.
- [TODO] Narzędzie Semantic Scholar i Google Scholar w tej sesji zwróciły błąd/limit; arXiv nie ma tu trafnych prac HCI. Spróbować przez DOI (Crossref) lub bezpośrednio.

### 3.3 Aplikacje do selekcji zdjęć (konkurencja)

- [P] Photo Mechanic: kontakt sheet + Loupe, przechodzenie po zdjęciach bardzo szybkie. Szybkość to cecha nr 1.
- [P] Narrative Select: cyfry = oceny, spacja = zoom, G = siatka, I = info; praca na skrótach, grupy "Scenes".
- [P] FastRawViewer: przy trzymanej strzałce ruch w tempie key-repeat, podgląd 100% renderowany dopiero przy zoomie; użytkownicy ustawiają własne skróty do kolorów.
- Wniosek: profesjonalista ocenia setki zdjęć na sesję. Każda animacja przy ocenianiu i nawigacji klawiszami musi być bardzo krótka
  i nigdy nie blokować następnego klawisza. Ruch dekoracyjny zostawiamy dla akcji rzadkich (otwarcie folderu, eksport, dialogi).
- [TODO] Lightroom, Apple Photos, Google Photos, Capture One, AfterShoot, Linear, Raycast, Figma, Arc: sprawdzić przejścia siatka->podgląd, wybór, feedback oceny.
- [TODO] Material 3 (tokeny czasu/easing: strona nie wyrenderowała tabeli), Apple spring (response/damping), View Transitions API, Web Animations API.

## 4. Wnioski, które zmieniają wcześniejszą listę

1. Punkt 2 z sekcji 2 ("sprężyste uderzenie" przy ocenie klawiszem) był za mocny. Według Kowalskiego/NN/g akcje klawiaturowe mają być
   prawie natychmiastowe. Poprawka: ocena z klawiatury dostaje jedynie bardzo krótki (<= 120 ms) feedback, a gdy użytkownik
   wciska klawisze szybko (np. > 4/s), animacje pomijamy całkiem (patrz B niżej).
2. Dzisiejsze `.fresh` animacje (pierścień draw 220 ms, kreski 170 + 110 ms opóźnienia, pop 260 ms) są "expressive" i odpalają się
   przy skrótach P i X, czyli akcjach częstych. Trzeba je skrócić albo zrobić zależne od tempa.
3. Wygładzenie przewijania strzałkami ma poparcie w badaniach (Klein & Bederson), więc to kandydat na wdrożenie, ale ze skokiem
   bez animacji przy szybkim key-repeat.

## 5. Rozszerzony backlog pomysłów (żywa lista, dopisujemy dalej)

Priorytet: P1 duży wpływ/mały koszt, P2 średni, P3 opcjonalne.

### A. System i spójność
- A1 [P1] Trzy poziomy częstości: Tier 0 (klawiatura: strzałki, 1-5, X, P) <= 120 ms, tylko opacity/scale, bez przesunięć;
  Tier 1 (mysz: hover, przyciski, menu) 83-200 ms; Tier 2 (rzadkie: modale, Loupe, Welcome) 200-300 ms. Zapisać jako tokeny/komentarz w `theme.css`.
- A2 [P1] Jedna definicja krzywych dla CSS i JS. Dziś CSS używa krzywych Carbon (`--ease-*`), a `motion.js` używa `cubicOut`/`backOut` ze Svelte,
  więc `growFrom`, `glide`, `pop` mają inny "charakter" niż reszta. Wspólny helper `bezier(x1,y1,x2,y2)` w JS z tych samych wartości.
- A3 [P1] Wynieść zahardkodowane czasy do tokenów (lista w sekcji 2, punkt 3). Dodać lint/test: zakaz literałów `ms` poza `theme.css` i `motion.js`.
- A4 [P2] `--t-instant` 83 ms -> ok. 100 ms (Carbon 90-120, NN/g 100 ms jako próg "natychmiast ale widoczne").
- A5 [P2] Reduced motion: dziś wszystko zwija się do 1 ms. Lepiej: "reduce, not remove": zostawić ok. 100 ms przenikanie (opacity),
  usunąć ruch (translate, scale, obrót, rysowanie ścieżek), a spinner zastąpić pulsowaniem opacity. Zgodne z MDN/Emil/WCAG 2.3.3.
- A6 [P2] Interakcje z `@media (hover: hover)`, żeby hover nie "przylepiał się" na ekranach dotykowych.

### B. Tempo i klawiatura (najważniejsze dla culling)
- B1 [P1] Ochrona szybkiego tempa: licznik zdarzeń klawiszy; gdy odstęp < ok. 250 ms, `.fresh` animacje są pomijane, a stan ustawia się natychmiast.
  Animacje nie mogą się kolejkować (stop starej przed startem nowej).
- B2 [P1] Skrócić ocenę/pick/reject: pierścień i kreski do ok. 120 ms, bez opóźnień 60/110 ms; w trybie szybkim zera.
- B3 [P2] Płynne przewijanie siatki strzałkami: rAF glide 120-160 ms z `cubicOut`, anulowane przy key-repeat (badanie: poprawa czasu i błędów).
- B4 [P2] Kursor (`figure.cur`) zostaje natychmiastowy (83-100 ms tło); ewentualnie pojedynczy pierścień kursora przesuwany `transform` (FLIP), jeśli test wypadnie dobrze.
- B5 [P2] Przełącznik "Tryb szybki / Quick culling" w Ustawieniach: wyłącza dekoracyjne animacje oceniania (zostaje stan końcowy).

### C. Ikony (Icon.svelte)
- C1 [P1] Architektura: rozbić ścieżki na grupy/części, żeby ruszać części ikony (np. rzęsy, promienie, strzałka). Dodać `data-anim` i CSS wyzwalany przez
  `:global(button:hover) .ic[data-anim]`, `:active` i klasę stanu (`.busy`, `.open`). Czasy z tokenów, reduced motion działa automatycznie.
- C2 [P1] Propozycje na ikonę: gear (obrót 45° hover, 90° przy otwarciu), refresh (obrót przy ładowaniu), undo/redo (przesunięcie strzałki 2 px w swoją stronę),
  chevron/down (obrót 180° zamiast podmiany), check (rysowanie, jak tick w Sidebarze), star (pop + wypełnianie), flag (lekkie "łopotanie"),
  sun (promienie obracają się wolno na hover), motion (kreski przesuwają się), blur (wewnętrzny okrąg pulsuje jak ostrość), eyeClosed (powieka mruga),
  folder (pokrywa się uchyla), export (strzałka w górę), search (soczewka przechyla się), sparkle (migotanie, gdy sugestia gotowa), plus/minus (morf).
- C3 [P2] Morfowanie par: eye <-> eyeClosed (filtr oczu), sidebar otwarty/zamknięty, plus <-> minus, play/pause jeśli się pojawi.
- C4 [P2] Jednolite rozmiary: dziś 12/14/16 bez reguły. Ustalić skalę (12 w znacznikach, 14 w przyciskach, 16 w topbarze) i kolor przez `currentColor` z przejściem koloru.
- C5 [P3] Stan "wyłączona" ikony: opacity z przejściem, a nie skokiem.

### D. Siatka i zaznaczenie
- D1 [P1] Odznaczenie (`check` badge) znika natychmiast (`{#if}`): dodać krótkie wyjście (scale+fade 90 ms).
- D2 [P1] Fade miniatury przy każdym `onload` powoduje migotanie przy szybkim scrollu (również dla zbuforowanych): pomijać fade, gdy obraz był gotowy od razu (`img.complete` przy montowaniu).
- D3 [P2] Undo (Ctrl+Z) powinno odtwarzać animację wstecz (kreski się "wycierają", pierścień zanika), spójnie z `history.js`.
- D4 [P2] Zmiana filtra/sortowania/grupowania serii: jedno przejście FLIP (animate:flip) dla widocznych kafelków (limit np. do 100, bo wirtualizacja), reszta crossfade 120 ms. (Heer & Robertson: jeden ruch, nie kroki.)
- D5 [P2] Gwiazdki: kolejne gwiazdki wypełniają się z opóźnieniem 20-25 ms tylko przy myszy; przy klawiszu pojedynczy pop.
- D6 [P3] Pierwsze załadowanie folderu: kafelki pojawiają się z lekkim stagger (max 8 × 20 ms), tylko przy pierwszym wypełnieniu ekranu.
- D7 [P2] Selekcja prostokątem/shift: podświetlanie bez opóźnień; licznik zaznaczonych "toczy się" (crossfade cyfr).

### E. Loupe, zoom, porównanie
- E1 [P1] Zmiana zdjęcia w Loupe (strzałki): najpierw miniatura (natychmiast), potem pełny obraz z crossfade 120-160 ms (blur-up), zamiast pustki/skoku. Bez spinnera.
- E2 [P2] Zoom: pęd i "gumka" na krawędziach (Spring już jest w Pane); powrót do fit z lekkim zwolnieniem. Uważać na wyzwalacze przedsionkowe: skalowanie dużych obiektów ma być krótkie i wyłączalne.
- E3 [P2] Ramki twarzy (F/B): pojawiają się z krótkim fade i delikatnym stagger 30 ms; przy zoomie do twarzy płynny `glide` bez nadmiernego odbicia.
- E4 [P3] Przypięcie do porównania (C): ikona "klika" i miniatura wlatuje do paska (flip już jest).
- E5 [P3] Pasek miniatur w Loupe: aktualna miniatura wjeżdża na środek (translate), reszta przesuwa się płynnie.

### F. Panele, dialogi, toasty, statusy
- F1 [P1] `Sidebar` używa `transition:slide` (animuje szerokość/wysokość/padding = układ strony). Zmienia szerokość siatki w każdej klatce
  (ResizeObserver przelicza kolumny, miniatury się przestawiają). Alternatywy: `fly` z `transform` i jednorazowa zmiana układu, albo `contain: layout`.
  `.gbody` (wysokość grup) mniejszy problem, ale można `grid-template-rows: 0fr -> 1fr`.
- F2 [P2] Toasty: ikona rodzaju (check/x) z rysowaniem, pasek czasu do zamknięcia, pauza po najechaniu, akcja "Cofnij" z odliczaniem.
- F3 [P2] StatusBar: postęp analizy jako pasek `scaleX` (a nie `width`), zakończenie: znak check rysowany; liczby w liczniku z płynną zmianą.
- F4 [P3] Dialogi: zamykanie szybsze niż otwieranie (asymetria 200/140 ms), wyjście z `--ease-exit` (Carbon).
- F5 [P3] Menu kontekstowe: pojawianie się od punktu kliknięcia (`transform-origin`), bez opóźnień w kolejnych pozycjach.
- F6 [P3] Drag-drop folderu na okno: strefa upuszczenia z przerywaną ramką, która "oddycha".

### G. Wydajność (warunek płynności 60 fps)
- G1 [P1] `backdrop-filter: blur(4px)` na każdym znaczniku kafelka (`.badge`, `.flags i`, `.rawtag`, `.pick`, `.check`) przy setkach kafelków kosztuje przy scrollu:
  zamienić na pełne tło `rgba(...)` bez blura.
- G2 [P2] Transition po `width`: pasek postępu, `.line` w Tabs, `.thumbpos` w QuickBar -> `transform: scaleX/translateX` (sekcja 2, punkt 4).
- G3 [P2] `will-change` tylko podczas animacji (dziś na stałe w Pane i Zoom100), `contain: paint` na kafelkach.
- G4 [P2] Skrypt pomiarowy: nagranie trace (chrome-devtools) dla scrolla, serii ocen i otwarcia Loupe; próg: brak long frames > 50 ms.

### H. Dostępność i testy
- H1 [P1] Test jednostkowy `dur()`/tokenów i test "grep" zakazujący twardych ms (patrz A3). Ustalić runner (cache Vitest istnieje w `node_modules/.vite`).
- H2 [P2] Zrzuty/nagrania "przed i po" dla Reduce motion on/off oraz dla szybkiej serii klawiszy.
- H3 [P2] SC 2.2.2: shimmer, spinner i intro Welcome to animacje automatyczne; sprawdzić, że da się je zatrzymać lub kończą się same (intro już można pominąć).
- H4 [P3] Focus: animowany pierścień fokusu (`outline-offset` 80 ms) tylko dla `:focus-visible`.

## 6. Zrobione (2026-12-13, zweryfikowane: `npm test` 18/18, `vite build` bez ostrzeżeń, test w przeglądarce Edge na kopii 40 zdjęć)

- A1 trzy poziomy częstości opisane w `theme.css`, nowe tokeny `--t-key` 110 ms, `--t-spin`, `--t-shimmer`.
- A2 krzywe JS = krzywe CSS: `bezier()` i `easeOut/easeStd/easeExit/easeSpring` w `motion.js`; `growFrom`, `glide`, `pop` z nich korzystają. Test pilnuje zgodności z `theme.css`.
- A3 (częściowo) czasy w Grid, Icon i spinnerze StatusBar są z tokenów; test blokuje literały ms w Grid i Icon. Zostają Welcome i kilka drobiazgów.
- A4 `--t-instant` 83 -> 100 ms.
- A5 (częściowo) `fdur()`: fade'y zostają 100 ms przy "Ogranicz ruch" (Modal, Loupe, QuickBar). CSS nadal zwija wszystko do 1 ms.
- A6 (częściowo) hover przycisków tylko na urządzeniach z hoverem.
- B1 ochrona tempa: kolejna ocena w ciągu 280 ms nie animuje się (`markPace`); sprawdzone: pierwsza animuje, szybka seria nie, po pauzie znów tak.
- B2 pierścień, kreski i pop znaczników skrócone do `--t-key` (wcześniej 220/170 ms plus opóźnienia).
- B3 płynne przewijanie siatki strzałkami (150 ms, ease-out); bez glide przy key-repeat < 90 ms, dalekim skoku i Reduce motion; koło myszy i klik w pasek go zatrzymują. Sprawdzone: 10 kroków pośrednich 0 -> 69 px.
- B5 przełącznik "Szybka selekcja" w Ustawieniach (View), zapisany w preferencjach, po polsku też.
- C1 Icon.svelte: ikony z częściami (`p0`, `p1`) i ruchem na hover (CSS, tokeny), propy `spin` i `draw`, wciśnięcie ikony 0.92.
- C2 ruchy: gear 45 deg, refresh (obrót; w TopBar kręci się podczas skanowania), undo/redo, export, search, sparkle, star, flag, folder, plus/x/close 90 deg, help, promienie słońca, strzałka "motion", rzęsy eyeClosed, źrenica eye, środek blur. Chevrony już się obracały.
- D1 znacznik zaznaczenia ma wyjście (`shrinkOut` 90 ms) i rysowany tick.
- D2 miniatury z cache pojawiają się bez fade (koniec migotania przy scrollu).
- F2 (częściowo) toasty mają rysowany tick lub krzyżyk w kolorze rodzaju.
- F3 (częściowo) tick "finished" w StatusBar rysowany.
- G1 usunięty `backdrop-filter: blur` ze znaczników kafelka.
- G2 (częściowo) podkreślenie zakładek porusza się przez `transform` (bez `width`).
- H1 testy ruchu w `src/lib/motion.test.js`, skrypt `npm test` w `ui/package.json`.

## 6b. Druga tura (2026-12-13): reszta listy

Zrobione i sprawdzone w przeglądarce (czysty stan, 37 kopii zdjęć), `npm test` 21/21, `vite build` bez ostrzeżeń:

- A3 dokończone: sekwencja startowa Welcome z tokenów `--t-intro-*`; lint w teście pilnuje Grid i Icon.
- A5 dokończone: CSS "Ogranicz ruch" zostawia przejścia samej przezroczystości i kolorów (100 ms), a przesunięcia, skale, rysowanie i spinner zwija do końca. Sprawdzone: `transition-property` zawiera tylko opacity i kolory.
- C5: wyłączenie przycisku (opacity) przechodzi płynnie razem z ikoną.
- D3: zdjęty Pick i zdjęte Reject znikają z krótkim zwężeniem (`markOut`); w szybkiej serii i w trybie szybkim bez animacji. (Odtwarzanie rysowania "wstecz" pominięte: byłoby dłuższe niż sama zmiana.)
- D4: zmiana filtra, sortowania, grupowania lub folderu daje jedno krótkie "mrugnięcie" siatki (160 ms), bez sekwencji kroków (Heer i Robertson). Prawdziwy FLIP pominięty: kafelki są wirtualizowane i kluczowane pozycją.
- E1: sprawdzone, że już istniało (miniatura pod podglądem 2048 px, fade 200 ms).
- E2 (częściowo): bezwładność przesuwania w widoku 100% (wyhamowanie, zatrzymanie na krawędzi zdjęcia, bez odbicia; bez ruchu, gdy ręka stanęła przed puszczeniem). Sprawdzone: po puszczeniu widok jedzie jeszcze ok. 400 px, potem staje.
- E3: ramki twarzy pojawiają się kolejno (co ok. 33 ms).
- F2: toast ma pasek czasu i zatrzymuje się pod wskaźnikiem (po zjechaniu minimum 0,8 s). Sprawdzone: toast pod myszą zostaje po 5 s, po zjechaniu znika.
- F4: dialog znika szybciej niż wchodzi (120 ms, krzywa wyjścia).
- G4: `tools/motion-perf.mjs` mierzy klatki (przytrzymana strzałka, szybka seria ocen, otwarcie i zamknięcie Loupe). Wynik w headless Edge bez GPU na 37 zdjęciach: mediana 16,7 ms, p95 16,8 ms, 0 długich klatek. Uwaga: to mała próba, na prawdziwym folderze z setkami zdjęć trzeba powtórzyć.
- H1: testy rozszerzone (21).
- H4: pierścień fokusu dojeżdża z odległości 5 px (100 ms).
- Dodatkowo (odkryte przy sprawdzaniu): w Loupe gwiazdki i znaczniki podskakiwały przy każdym przejściu strzałką do ocenionego zdjęcia. Teraz tylko dla zdjęcia ocenionego przed chwilą (`app.fresh`), w czasie `--t-key`. Jeden globalny `@keyframes pop` zamiast trzech.

Świadomie nie zrobione (z uzasadnieniem):

- B4 pierścień kursora poruszany animacją: zasada "nie animuj akcji z klawiatury"; kursor zostaje natychmiastowy.
- C3 morfowanie par ikon i C4 skala rozmiarów: mała korzyść; rozmiary 12/14/16 są w praktyce stałe (znaczniki/przyciski/pasek).
- D5 sekwencyjne wypełnianie gwiazdek (opóźnienia przekroczyłyby tier 0), D6 stagger przy pierwszym ładowaniu i D7 licznik z płynną zmianą cyfr: dekoracja bez wartości dla selekcji.
- E4 animacja przypięcia, E5 centrowanie miniatury w pasku, rubber band przy zoomie.
- F1 Sidebar: zostaje `slide`; wnętrze ma stałą szerokość (`.inner`), więc tekst się nie łamie, tylko siatka płynnie się przelicza. Do zmiany tylko, jeśli pomiar na dużym folderze pokaże długie klatki.
- F3 pasek postępu StatusBar już działa na `scaleX`; w Sidebarze i `.thumbpos` zostają `width` (scaleX zniekształciłby zaokrąglenia).
- F5 menu kontekstowe otwiera się natychmiast celowo (odpowiada na kliknięcie, które już się wydarzyło).
- F6 przeciąganie folderu na okno: przeglądarka nie podaje ścieżki folderu, więc aplikacja nie może go przyjąć.
- G3 `contain: paint` na kafelku obcinałby pierścień Pick (wystaje o 8 px); `will-change` w Pane/Zoom100 zostaje (duże, stale przesuwane warstwy).
- H3 spinner i shimmer to ruch automatyczny: mechanizmem zatrzymania jest ustawienie "Ogranicz ruch" (WCAG 2.2.2); intro Welcome można pominąć.

## 6c. Trzecia tura (2026-12-13): audyt agentów + doradca

Audyt: 2 agenci przeczytali paski (App, TopBar, StatusBar, QuickBar, Tabs, tip) i panele (Sidebar, Settings, Shortcuts, Help, Inspector). Trzy kolejne audyty (siatka i okna, Loupe/Zoom, logika) zablokował auto-mode (hook zmieniał wejście), więc okna dialogowe (Export, Suggest, Browse, ContextMenu) przeczytane ręcznie. Doradca ustalił kolejność: najpierw naprawić łamanie własnych reguł, potem dodać krótką listę animacji tylko dla myszy.

**Reguła nadrzędna (tier 0 w całej aplikacji):** `motion.js` pamięta ostatnie wejście (`keydown` = klawisz, `pointerdown` = mysz). `kdur()/kfdur()` dają 0 po klawiszu, `rise/riseOut/kfade` używają `kdur`. Bramkowanie robią wyłącznie przejścia Svelte w chwili startu: reguły CSS zależne od żywej flagi (`html[data-input]`) odpadły, bo po klawiszu i kliknięciu odtwarzałyby animację ponownie (wychwycone przez doradcę, sprawdzone w Edge: 0 animacji w `.pane` po Tab + kliknięciu). Svelte czyta parametry przejścia w chwili startu, więc ten sam panel rusza po kliknięciu i pojawia się od razu po skrócie (sprawdzone w Edge: Help `?` opacity 1 po 25 ms, klik ~0.7 po 67 ms).

Naprawione łamanie reguł:
- Help, Inspector, Modal (Ustawienia Ctrl+,), Pane Ustawień, Tabs (strzałki), menu folderu: po klawiszu bez ruchu.
- Sidebar: `slide` (szerokość, relayout siatki co klatkę) zastąpiony przez `rise` (opacity + translateX −8 px); sekcje zamiast `slide` wysokości mają `rise` y −4 px.
- Pasek postępu w Sidebarze: `width` zamienione na `scaleX` + `translateX` (3 warstwy).
- QuickBar: kciuk segmentu `width` → `scaleX` względem najszerszej opcji (rogi zostają okrągłe, bo skala ≈ 1); szukajka ma stałą szerokość 180 px zamiast animowanej.

Dodane (tylko mysz, tylko transform/opacity):
- wyjście menu folderu (100 ms), wejście komunikatu błędu w TopBar, fade bloku `.job`/`.setup` na pasku stanu, fade siatki po otwarciu folderu, `out:scale` kropki aktywnego filtra, sprężynka klikniętej gwiazdki filtra, nacisk wiersza filtra (`scale 0.99`), nacisk gałki przełącznika (`scaleX 1.25`), uniesienie karty otoczenia (`translateY −2 px`), nudge licznika (`use:bump`, 100 ms, tylko do 500 ms po własnym kliknięciu: skan w tle i klawisze go nie wywołują), wejście wyniku/błędu w Export, fade listy folderów w Browse po zmianie ścieżki.

Świadomie pominięte (doradca): fade histogramu / puls ostrzeżenia o przepaleniu / fade EXIF (odpalałyby się przy każdej strzałce), nieskończony puls ładowania, "stacked glyph" zamiast przejścia koloru (globalna reguła `button` już robi kolor w 100 ms), własny suwak zakresu (koszt per przeglądarka), fade stopki (nie usuwa skoku wysokości), Suggest (okno zamyka się po Apply).

Build: `build.rs` śledzi teraz `ui/dist` (wcześniej `-SkipUi` mógł wbudować stary interfejs). Testy: `npm test` 25/25 (nowe: bramka klawiatury, `rise` tylko opacity/transform, `bump`, brak transition width/height w Sidebar/QuickBar/Tabs). Pozostaje test wydajności na dużym folderze (`tools/motion-perf.mjs`).

## 7. Dziennik sesji

- 2026-12-13 (wdrożenie): sekcja 6, testy i weryfikacja w przeglądarce, patrz wyżej.
- 2026-12-13 (druga tura): sekcja 6b; poza listą zostają tylko punkty z uzasadnieniem.
- 2026-12-13: audyt kodu UI, przegląd NN/g, Carbon, Apple HIG, Kowalski, WCAG/MDN, 4 prace naukowe, 3 aplikacje do selekcji zdjęć. Plik utworzony.
- 2026-12-13 (trzecia tura): sekcja 6c; bramka wejścia klawisz/mysz, usunięte animacje layoutu, ~14 nowych animacji dla myszy.
