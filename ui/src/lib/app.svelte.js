// Application state shared by all components (Svelte 5 runes in a class).
// The current photo is tracked by id (`curId`), not by index: the visible list changes with filters,
// sorting and marks, and the cursor has to survive that.
import { untrack } from 'svelte';
import { markPace } from './motion.js';
import { t as tr, plural } from './i18n.svelte.js';
import { LEVELS } from './flags.js';
import { buildCards, moveIndex, seriesCard } from '../grid.js';
import { applyView, counts, defaultFilter, isActive } from './filter.js';
import { createHistory, record, takeUndo, takeRedo, undoChanges, redoChanges } from './history.js';
import { rangeIds, toggleId } from './selection.js';
import { chooseInSeries } from './suggest.js';
import { getJSON, postJSON, fetchAllPhotos } from './api.js';

const PREFS_KEY = 'restcull_prefs';
const loadPrefs = () => { try { return JSON.parse(localStorage.getItem(PREFS_KEY) || '{}') || {}; } catch { return {}; } };
const PREFS = loadPrefs();
export const THUMB = { min: 110, max: 340, step: 30 };
export const SURROUNDS = ['dark', 'dim', 'gray'];
const clampThumb = (v) => Math.max(THUMB.min, Math.min(THUMB.max, Math.round(Number(v) || 170)));
const ratingText = (v) => (v === -1 ? tr('Rejected') : v === 0 ? tr('Rating cleared') : '★'.repeat(v));

class AppState {
  // folder and photos
  dirs = $state([]);
  dirId = $state(null);
  items = $state([]);
  total = $state(0);
  progress = $state(null);
  setupMsg = $state('');
  error = $state('');

  // view
  filter = $state(defaultFilter());
  sort = $state('order');
  grouped = $state(true);
  cols = $state(1); // columns of the grid, set by Grid (arrow keys need it)

  // cursor and selection
  curId = $state(null);
  sel = $state(new Set());
  anchorId = $state(null);

  // panels
  loupe = $state(false);
  loupeFrom = $state(null); // DOMRect of the tile the loupe grows from
  helpOpen = $state(false);
  exportOpen = $state(false);
  suggestOpen = $state(false);
  browse = $state(null);
  pins = $state([]); // ids pinned for comparison (up to 3); shown next to the current photo
  zoomTrack = $state(null);
  showBoxes = $state(true);
  // zoom at 100 %: one view (centre in image fractions + scale) shared by all frames shown, so panning
  // and zooming follow when the frame changes or two frames are compared side by side
  zoom100 = $state(false);
  zv = $state({ s: 0, cx: 0.5, cy: 0.5 }); // s = CSS px per image px; 0 = not set yet (100 % of the screen)
  inspector = $state(false);
  info = $state({}); // photo id -> EXIF text fields
  sensitivity = $state('balanced'); // gentle | balanced | strict: how strict the server's flags are

  settingsOpen = $state(false);
  settingsTab = $state('general');
  menu = $state(null); // right-click menu on a tile: { x, y, id }

  // preferences (remembered in the browser)
  autoAdvance = $state(!!PREFS.autoAdvance);
  sidebar = $state(PREFS.sidebar ?? true); // the filter panel on the left (Ctrl+B)
  thumb = $state(clampThumb(PREFS.thumb ?? 170)); // smallest width of a grid tile in px (- and = keys)
  surround = $state(SURROUNDS.includes(PREFS.surround) ? PREFS.surround : 'dim'); // behind the photo in the large view
  reduceMotion = $state(!!PREFS.reduceMotion);
  quickCull = $state(!!PREFS.quickCull); // no animation on marks made with the keys (the finished mark only)
  showCompo = $state(!!PREFS.showCompo); // composition guides and notes in the large view (K)

  toasts = $state([]);
  history = createHistory();
  historyVersion = $state(0); // bumps on every history change (the history object itself is not reactive)

  view = $derived(applyView(this.items, this.filter, this.sort, this.grouped));
  byId = $derived(new Map(this.items.map((it) => [it.id, it])));
  stats = $derived(counts(this.items));
  filtered = $derived(isActive(this.filter));
  groupedEff = $derived(this.grouped); // series group in every sort order (filter.js applyView)
  built = $derived(buildCards(this.view, this.groupedEff));
  cards = $derived(this.built.cards);
  fi = $derived.by(() => {
    if (!this.view.length) return -1;
    const i = this.curId == null ? -1 : this.view.findIndex((x) => x.id === this.curId);
    return i < 0 ? 0 : i;
  });
  current = $derived(this.fi >= 0 ? this.view[this.fi] : null);
  cardIdx = $derived(this.fi >= 0 ? this.built.cardOf[this.fi] : -1);
  curCard = $derived(this.cardIdx >= 0 ? this.cards[this.cardIdx] : null);
  frames = $derived(this.curCard && this.curCard.n > 1 ? this.view.slice(this.curCard.start, this.curCard.start + this.curCard.n) : []);
  nSeries = $derived(this.cards.filter((c) => c.n > 1).length);
  canUndo = $derived((this.historyVersion, this.history.past.length > 0));
  canRedo = $derived((this.historyVersion, this.history.future.length > 0));

  savePrefs() {
    const p = { autoAdvance: this.autoAdvance, sidebar: this.sidebar, thumb: this.thumb, surround: this.surround, reduceMotion: this.reduceMotion, quickCull: this.quickCull, showCompo: this.showCompo };
    try { localStorage.setItem(PREFS_KEY, JSON.stringify(p)); } catch { /* private mode: the settings last this session */ }
  }

  setPref(key, value) {
    this[key] = key === 'thumb' ? clampThumb(value) : value;
    this.savePrefs();
  }

  // one step of the thumbnail size (- and = keys, the slider in the status bar)
  thumbStep(dir) {
    this.setPref('thumb', this.thumb + dir * THUMB.step);
  }

  // ---------- loading ----------
  async refreshState() {
    try {
      const j = await getJSON('/api/state');
      this.dirs = j.dirs;
      this.setupMsg = j.setup || '';
      if (j.sensitivity && !this.#sensBusy) this.sensitivity = j.sensitivity; // not while a click is on its way
    } catch { /* server restarting: the next poll retries */ }
  }

  // A reload runs while the user keeps marking (the server reloads after every pipeline phase). Marks that
  // come back while it is in flight may be missing from its snapshot, so their current state is kept.
  #loadSeq = 0;
  #touched = null; // ids marked while a reload is in flight
  async loadPhotos(id) {
    const seq = ++this.#loadSeq;
    const touched = (this.#touched = new Set());
    try {
      const { items, total } = await fetchAllPhotos(id);
      if (seq !== this.#loadSeq) return; // a newer reload is on its way
      const keep = this.curId; // read after the request: the user may have moved while it was out
      const same = this.dirId === id;
      if (same) {
        for (const it of items) {
          const cur = touched.has(it.id) ? this.byId.get(it.id) : null;
          if (cur) { it.rating = cur.rating; it.label = cur.label; it.pick = cur.pick; }
        }
      } else {
        this.sel = new Set(); this.pins = []; this.history = createHistory(); this.historyVersion++;
      }
      this.dirId = id;
      this.items = items;
      this.total = total;
      if (same && this.sel.size) {
        const present = new Set(items.map((x) => x.id));
        this.sel = new Set([...this.sel].filter((x) => present.has(x)));
      }
      this.curId = keep != null && items.some((x) => x.id === keep) ? keep : items[0]?.id ?? null;
      // faces fetched before the analysis caught up are empty: forget them so the loupe asks again
      for (const k of Object.keys(this.faces)) if (!this.faces[k]?.faces?.length && !this.faces[k]?.compo) delete this.faces[k];
    } catch (e) {
      if (seq === this.#loadSeq) this.error = String(e.message || e); // a superseded load must not show its error
    } finally {
      if (seq === this.#loadSeq) this.#touched = null;
    }
  }

  async startScan(path) {
    this.error = '';
    try { await postJSON('/api/dirs', { path }); } catch (e) { this.error = String(e.message || e); }
  }

  // ---------- cursor and selection ----------
  goTo(id, { keepSel = false } = {}) {
    if (id == null) return;
    this.curId = id;
    if (!keepSel) { this.sel = new Set(); this.anchorId = id; }
  }

  gotoIndex(i, opts) {
    if (!this.view.length) return;
    const k = Math.max(0, Math.min(this.view.length - 1, i));
    this.goTo(this.view[k].id, opts);
  }

  gotoCard(c, opts) {
    if (c >= 0 && c < this.cards.length) this.gotoIndex(this.cards[c].start, opts);
  }

  clickTile(id, { ctrl = false, shift = false } = {}) {
    if (shift && this.anchorId != null) {
      const ids = rangeIds(this.view, this.anchorId, id);
      this.sel = new Set(ctrl ? [...this.sel, ...ids] : ids);
      this.curId = id;
    } else if (ctrl) {
      const base = this.sel.size ? this.sel : new Set(this.curId != null ? [this.curId] : []);
      this.sel = toggleId(base, id);
      this.curId = id;
      this.anchorId = id;
    } else {
      this.goTo(id);
    }
  }

  move(key, extend) {
    if (!this.view.length) return;
    let target;
    if (this.loupe) {
      const d = key === 'ArrowLeft' || key === 'ArrowUp' ? -1 : 1;
      target = this.view[Math.max(0, Math.min(this.view.length - 1, this.fi + d))];
    } else {
      const c = moveIndex(this.cardIdx, key, this.cols, this.cards.length);
      target = this.view[this.cards[c].start];
    }
    if (extend) this.extendTo(target.id);
    else this.goTo(target.id);
  }

  extendTo(id) {
    if (this.anchorId == null) this.anchorId = this.curId;
    this.sel = new Set(rangeIds(this.view, this.anchorId, id));
    this.curId = id;
  }

  jump(end, extend) {
    if (!this.view.length) return;
    const id = this.view[end ? this.view.length - 1 : 0].id;
    if (extend) this.extendTo(id);
    else this.goTo(id);
  }

  selectAll() {
    this.sel = new Set(this.view.map((x) => x.id));
  }

  clearSelection() {
    this.sel = new Set();
  }

  // C: pin the current photo (up to 3, the oldest drops out) or unpin it
  togglePin() {
    const id = this.current?.id;
    if (id == null) return false;
    if (this.pins.includes(id)) { this.pins = this.pins.filter((x) => x !== id); return false; }
    this.pins = [...this.pins, id].slice(-3);
    return true;
  }

  seriesStep(dir) {
    const c = seriesCard(this.cards, this.cardIdx, dir);
    if (c >= 0) this.gotoCard(c);
  }

  // The photos a mark applies to: the selection when more than one is selected, otherwise the current one.
  // In the grid a collapsed series card stands for its first frame.
  // Only selected photos still in the view count (a filter may have hidden some after they were marked).
  targets() {
    const sel = this.view.filter((x) => this.sel.has(x.id));
    if (sel.length > 1) return sel;
    return this.current ? [this.current] : [];
  }

  inView(id) {
    return id != null && this.view.some((x) => x.id === id);
  }

  // ---------- marks ----------
  // Marks, undo and redo run one after another: their requests can then never overtake each other,
  // and history always matches the order the server applied them in.
  #chain = Promise.resolve();
  #queue(fn) {
    const p = this.#chain.then(fn);
    this.#chain = p.catch(() => {});
    return p;
  }

  mark(changes, label, opts) {
    return this.#queue(() => this.#mark(changes, label, opts)).catch((e) => {
      this.notify(tr('Not saved: {e}', { e: e.message || e }), null, 'err'); // e.g. a malformed answer
    });
  }

  async #mark(changes, label, { advance = false, toast = true } = {}) {
    if (!changes.length) return;
    // where the cursor goes if the current photo leaves the view (filter) or auto-advance is on
    const fromId = this.curId;
    const ahead = this.view[this.fi + 1]?.id ?? null;
    const behind = this.view[this.fi - 1]?.id ?? null;
    let res;
    try {
      res = await postJSON('/api/mark', { changes });
    } catch (e) {
      this.notify(tr('Not saved: {e}', { e: e.message || e }), null, 'err');
      return;
    }
    this.applyStates(res.deltas.map((d) => [d.id, d.after]));
    const entry = record(this.history, label, res.deltas) ? this.history.past.at(-1) : null;
    if (entry) this.historyVersion++;
    if (this.sel.size) this.sel = new Set([...this.sel].filter((id) => this.inView(id)));
    if (this.curId === fromId) { // the user did not move on while the request was out
      // only when the marked photo is still the current one: a second quick key press for the photo we already left must not skip one
      if (advance && changes.length === 1 && changes[0].id === fromId && this.inView(ahead)) this.goTo(ahead);
      else if (!this.inView(this.curId)) {
        const n = [ahead, behind].find((id) => this.inView(id));
        if (n != null) this.goTo(n, { keepSel: true });
      }
    }
    if (toast && entry) {
      const n = entry.deltas.length;
      this.notify(n > 1 ? `${label} · ${n} ${plural(n, tr('photo'), tr('photos (2-4)'), tr('photos'))}` : label, { label: tr('Undo'), fn: () => this.undoEntry(entry) });
    }
  }

  applyStates(pairs) {
    const touched = [];
    for (const [id, s] of pairs) {
      this.#touched?.add(id);
      const it = this.byId.get(id);
      if (!it) continue;
      it.rating = s.rating;
      it.label = s.label;
      it.pick = s.pick;
      touched.push(id);
    }
    // tiles animate their new marks only while "fresh" (tiles are re-created while scrolling); marks made in a quick series
    // (a new one within 280 ms of the last) and all marks in Quick culling mode appear at once, so the animation never
    // lags behind the keys and never queues up
    const hurry = markPace(undefined, undefined, this.quickCull);
    this.fresh = hurry ? new Set() : new Set(touched);
    clearTimeout(this.#freshTimer);
    this.#freshTimer = setTimeout(() => (this.fresh = new Set()), 700);
  }
  fresh = $state(new Set());
  #freshTimer = 0;

  rate(v) {
    const t = this.targets();
    if (!t.length) return;
    // a single photo: the same rating again clears it
    const value = t.length === 1 && v !== 0 && t[0].rating === v ? 0 : v;
    this.mark(t.map((it) => ({ id: it.id, rating: value })), ratingText(value), { advance: this.autoAdvance && t.length === 1 });
  }

  setLabel(l) {
    const t = this.targets();
    if (!t.length) return;
    const off = t.every((it) => it.label === l);
    this.mark(t.map((it) => ({ id: it.id, label: off ? '' : l })), off ? tr('Label removed') : tr('Label {l}', { l: tr(l) }), { advance: this.autoAdvance && t.length === 1 });
  }

  togglePick() {
    const t = this.targets();
    if (!t.length) return;
    const on = !t.every((it) => it.pick);
    this.mark(t.map((it) => ({ id: it.id, pick: on })), on ? tr('Picked') : tr('Pick removed'), { advance: this.autoAdvance && t.length === 1 });
  }

  unflag() {
    const t = this.targets().filter((it) => it.pick || it.rating === -1);
    this.mark(t.map((it) => (it.rating === -1 ? { id: it.id, rating: 0, pick: false } : { id: it.id, pick: false })), tr('Flags cleared'));
  }

  chooseInSeries() {
    const ch = chooseInSeries(this.items, this.current);
    if (ch.length) this.mark(ch, tr('Kept this frame, rejected the rest'));
  }

  async replay(changes) {
    const res = await postJSON('/api/mark', { changes });
    this.applyStates(res.deltas.map((d) => [d.id, d.after]));
    return res.deltas;
  }

  undo() {
    return this.#queue(() => this.#undo());
  }

  redo() {
    return this.#queue(() => this.#redo());
  }

  // a toast's Undo / Redo acts on its own entry only while that entry is still the latest one
  undoEntry(entry) {
    return this.#queue(() => (this.history.past.at(-1) === entry ? this.#undo() : this.notify(tr('A newer change came after this one: use Ctrl+Z to step back'))));
  }

  redoEntry(entry) {
    return this.#queue(() => (this.history.future.at(-1) === entry ? this.#redo() : this.notify(tr('Another change came after this one: use Ctrl+Shift+Z'))));
  }

  async #undo() {
    const e = takeUndo(this.history);
    if (!e) return;
    this.historyVersion++;
    try {
      await this.replay(undoChanges(e));
      if (e.deltas.length === 1 && this.inView(e.deltas[0].id)) this.goTo(e.deltas[0].id);
      this.notify(tr('Undone: {l}', { l: e.label }), { label: tr('Redo'), fn: () => this.redoEntry(e) });
    } catch (err) {
      this.history.future.pop(); this.history.past.push(e); this.historyVersion++;
      this.notify(tr('Undo failed: {e}', { e: err.message || err }), null, 'err');
    }
  }

  async #redo() {
    const e = takeRedo(this.history);
    if (!e) return;
    this.historyVersion++;
    try {
      await this.replay(redoChanges(e));
      this.notify(tr('Redone: {l}', { l: e.label }), { label: tr('Undo'), fn: () => this.undoEntry(e) });
    } catch (err) {
      this.history.past.pop(); this.history.future.push(e); this.historyVersion++;
      this.notify(tr('Redo failed: {e}', { e: err.message || err }), null, 'err');
    }
  }

  // ---------- faces (loupe) ----------
  faces = $state({}); // photo id -> { faces: [...] }
  async ensureFaces(id) {
    if (id == null || untrack(() => this.faces[id])) return;
    this.faces[id] = { faces: [] }; // guard against fetching twice
    try { this.faces[id] = await getJSON(`/api/faces/${id}`); } catch { delete this.faces[id]; }
  }

  async ensureInfo(id) {
    const have = id == null ? null : untrack(() => this.info[id]);
    if (id == null || (have && !(have._error && Date.now() - have._at > 5000))) return; // an error is retried after 5 s
    this.info[id] = { _loading: true }; // guard against fetching twice
    try { this.info[id] = await getJSON(`/api/info/${id}`); } catch { this.info[id] = { _error: true, _at: Date.now() }; }
  }

  // ---------- toasts ----------
  #toastId = 0;
  #toastTimers = new Map(); // id -> { t: timer or 0 while held, start, left }
  notify(text, action = null, kind = 'info') {
    const id = ++this.#toastId;
    const ms = kind === 'err' ? 7000 : 4000;
    this.toasts = [...this.toasts.slice(-2), { id, text, action, kind, ms }];
    this.#toastTimers.set(id, { t: setTimeout(() => this.dismiss(id), ms), start: performance.now(), left: ms });
  }

  // a toast under the pointer stays (its life bar pauses too); it gets at least 0.8 s once the pointer leaves
  holdToast(id) {
    const e = this.#toastTimers.get(id);
    if (!e || !e.t) return;
    clearTimeout(e.t);
    e.t = 0;
    e.left -= performance.now() - e.start;
  }
  releaseToast(id) {
    const e = this.#toastTimers.get(id);
    if (!e || e.t) return;
    e.start = performance.now();
    e.t = setTimeout(() => this.dismiss(id), Math.max(800, e.left));
  }

  dismiss(id) {
    const e = this.#toastTimers.get(id);
    if (e) clearTimeout(e.t);
    this.#toastTimers.delete(id);
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  // ---------- sensitivity ----------
  // The server recomputes every flag from numbers it already stored (no photo is decoded again), then the list is reloaded.
  // Quick clicks: the control follows the clicks at once, requests go out one at a time and the last click wins.
  #sensSeq = 0;
  #sensBusy = false;
  async setSensitivity(level) {
    if (level === this.sensitivity) return;
    this.sensitivity = level;
    this.#sensSeq++;
    if (this.#sensBusy) return; // the running loop below sends the newest level when it is done
    this.#sensBusy = true;
    try {
      let sent;
      do {
        sent = this.#sensSeq;
        await postJSON('/api/sensitivity', { level: this.sensitivity });
      } while (sent !== this.#sensSeq);
      this.#sensBusy = false;
      await this.loadPhotos(this.dirId);
      this.notify(tr('Flags recalculated: {level}', { level: tr(LEVELS.find((l) => l.key === this.sensitivity)?.name ?? this.sensitivity) }));
    } catch (err) {
      this.#sensBusy = false;
      await this.refreshState(); // show what the server really uses
      this.notify(tr('Could not change the sensitivity: {e}', { e: err.message || err }), null, 'err');
    } finally {
      this.#sensBusy = false;
    }
  }

  // ---------- filters ----------
  resetFilter() {
    this.filter = defaultFilter();
  }
}

export const app = new AppState();
