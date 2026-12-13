<script>
  // Small line icons drawn for Restcull (24×24 grid, stroke = currentColor).
  // They answer the pointer: when the button (or menu row) they sit in is hovered, the icon makes one small move that
  // matches its meaning (gear turns, undo steps back, lashes drop...). `spin` turns a refresh icon while busy and `draw`
  // draws the strokes in (a tick that appears, a toast that confirms). Everything is CSS, on the theme.css tokens, so
  // the Reduce motion setting switches it all off at once. A value in P is one path string or a list of parts (p0, p1...)
  // so that a part can move on its own.
  let { name, size = 14, fill = false, title = '', spin = false, draw = false } = $props();
  const P = {
    eye: ['M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z', 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z'],
    eyeClosed: ['M3 10c2.4 3.2 5.4 4.8 9 4.8s6.6-1.6 9-4.8', 'M6.5 13.5 5 16 M12 15v3 M17.5 13.5 19 16'],
    blur: ['M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Z', 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Z', 'M3 12h2 M19 12h2 M12 3v2 M12 19v2'],
    sun: ['M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Z', 'M12 2v2 M12 20v2 M2 12h2 M20 12h2 M4.9 4.9l1.4 1.4 M17.7 17.7l1.4 1.4 M4.9 19.1l1.4-1.4 M17.7 6.3l1.4-1.4'],
    motion: ['M3 8h9 M2 12h13 M5 16h10', 'M17 7l5 5-5 5'],
    star: 'M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9Z',
    flag: 'M5 21V4 M5 4h11l-2 4 2 4H5',
    x: 'M6 6l12 12 M18 6 6 18',
    stack: 'M12 3 3 7.5l9 4.5 9-4.5Z M3 12l9 4.5 9-4.5 M3 16.5 12 21l9-4.5',
    undo: 'M9 14 4 9l5-5 M4 9h10.5a5.5 5.5 0 0 1 0 11H11',
    redo: 'M15 14l5-5-5-5 M20 9H9.5a5.5 5.5 0 0 0 0 11H13',
    search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Z M20 20l-3.5-3.5',
    folder: 'M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5Z',
    sparkle: 'M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8Z M19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8Z',
    export: 'M12 15V3 M7 8l5-5 5 5 M4 14v5a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-5',
    help: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18Z M9.5 9a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6V14 M12 17.5h.01',
    check: 'M5 12.5l4.5 4.5L19 7',
    chevron: 'M9 6l6 6-6 6',
    filter: 'M4 5h16l-6 7.5V19l-4 2v-8.5Z',
    compare: 'M12 3v18 M4 6h5v12H4Z M15 6h5v12h-5Z',
    face: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Z M9 10h.01 M15 10h.01 M8.5 15c1 1 2.1 1.5 3.5 1.5s2.5-.5 3.5-1.5',
    close: 'M6 6l12 12 M18 6 6 18',
    sidebar: 'M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Z M9 5v14',
    gear: 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z',
    grid: 'M4 4h6v6H4Z M14 4h6v6h-6Z M4 14h6v6H4Z M14 14h6v6h-6Z',
    loupe: 'M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z M3 16l5-5 4 4 3-3 6 6',
    down: 'M6 9l6 6 6-6',
    plus: 'M12 5v14 M5 12h14',
    minus: 'M5 12h14',
    refresh: 'M20 11a8 8 0 1 0-2.3 5.7 M20 4v7h-7',
    image: 'M4 5h16v14H4Z M4 15l4-4 4 4 3-3 5 5 M15 9h.01',
  };
  const parts = $derived([].concat(P[name] ?? ''));
</script>

<svg class="ic" class:spin class:draw data-i={name} width={size} height={size} viewBox="0 0 24 24" fill={fill ? 'currentColor' : 'none'} stroke="currentColor"
  stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden={title ? undefined : 'true'} role={title ? 'img' : undefined}>
  {#if title}<title>{title}</title>{/if}
  {#each parts as d, i}<path class="p{i}" {d} pathLength={draw ? 1 : undefined} />{/each}
</svg>

<style>
  .ic { display: inline-block; vertical-align: -2px; flex: none; transform-origin: 50% 50%; }
  .ic path { transform-origin: 12px 12px; }
  /* a spinner and a drawn-in stroke */
  .ic.spin { animation: ic-spin var(--t-spin) linear infinite; }
  .ic.draw path { stroke-dasharray: 1; animation: ic-draw var(--t-fast) var(--ease-out) backwards; }
  @keyframes ic-spin { to { transform: rotate(360deg); } }
  @keyframes ic-draw { from { stroke-dashoffset: 1; } to { stroke-dashoffset: 0; } }

  /* the rest state eases back as well (transition on the icon, move on hover); only on devices that hover */
  .ic, .ic path { transition: transform var(--t-fast) var(--ease-std); }
  @media (hover: hover) {
    :global(:is(button, a, [role="menuitem"], summary):hover:not(:disabled)) .ic[data-i="gear"] { transform: rotate(45deg); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="refresh"]:not(.spin) { transform: rotate(180deg); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="undo"] { transform: translateX(-2px); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="redo"] { transform: translateX(2px); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="export"] { transform: translateY(-2px); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="search"] { transform: rotate(-12deg); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="sparkle"] { transform: scale(1.15) rotate(12deg); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="star"] { transform: scale(1.18); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="flag"] { transform: rotate(-8deg); transform-origin: 5px 21px; }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="folder"] { transform: translateY(-1px); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="plus"] { transform: rotate(90deg); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="x"],
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="close"] { transform: rotate(90deg); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="help"] { transform: scale(1.1); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="sun"] .p1 { transform: rotate(45deg); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="motion"] .p1 { transform: translateX(2px); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="eyeClosed"] .p1 { transform: translateY(1.5px); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="eye"] .p1 { transform: scale(1.3); }
    :global(:is(button, a, [role="menuitem"]):hover:not(:disabled)) .ic[data-i="blur"] .p1 { transform: scale(1.25); }
  }
  /* a press: the icon sinks a little further than its button (tier 1) */
  :global(:is(button, [role="menuitem"]):active:not(:disabled)) .ic { transform: scale(0.92); }
</style>
