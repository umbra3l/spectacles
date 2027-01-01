/**
 * Spectacles icon set — drawn on a 24px grid, 1.6 stroke, round caps/joins.
 * Each entry is the inner SVG markup; render through the `icon` snippet in
 * +page.svelte so stroke and sizing stay consistent everywhere.
 */
export const ICONS = {
  back: '<path d="M15 5l-7 7 7 7"/>',
  forward: '<path d="M9 5l7 7-7 7"/>',
  arrowLeft: '<path d="M19 12H5"/><path d="M11 6l-6 6 6 6"/>',
  arrowRight: '<path d="M5 12h14"/><path d="M13 6l6 6-6 6"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/>',
  sync: '<path d="M20 12a8 8 0 0 1-13.6 5.7"/><path d="M4 12a8 8 0 0 1 13.6-5.7"/><path d="M17.5 3v3.5H14"/><path d="M6.5 21v-3.5H10"/>',
  sliders:
    '<path d="M4 7h9"/><path d="M17 7h3"/><circle cx="15" cy="7" r="2"/><path d="M4 17h3"/><path d="M11 17h9"/><circle cx="9" cy="17" r="2"/>',
  note: '<path d="M5 4.5h14v11l-4 4H5z"/><path d="M15 19.5v-4h4"/><path d="M8.5 9h7"/><path d="M8.5 12.5h4"/>',
  plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
  close: '<path d="M6 6l12 12"/><path d="M18 6L6 18"/>',
  grid: '<rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/>',
  list: '<path d="M9 6h11"/><path d="M9 12h11"/><path d="M9 18h11"/><path d="M4.5 6h.01"/><path d="M4.5 12h.01"/><path d="M4.5 18h.01"/>',
  chevronDown: '<path d="M6 9.5l6 6 6-6"/>',
  chevronRight: '<path d="M9.5 6l6 6-6 6"/>',
  sort: '<path d="M7 4v16"/><path d="M3.5 16.5L7 20l3.5-3.5"/><path d="M17 20V4"/><path d="M13.5 7.5L17 4l3.5 3.5"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2"/><path d="M12 19.5v2"/><path d="M2.5 12h2"/><path d="M19.5 12h2"/><path d="M5 5l1.4 1.4"/><path d="M17.6 17.6L19 19"/><path d="M19 5l-1.4 1.4"/><path d="M6.4 17.6L5 19"/>',
  moon: '<path d="M20 13.5A8 8 0 0 1 10.5 4 8 8 0 1 0 20 13.5z"/>',
  auto: '<circle cx="12" cy="12" r="8.5"/><path d="M12 3.5v17"/><path d="M12 3.5a8.5 8.5 0 0 1 0 17" fill="currentColor" stroke="none" opacity="0.35"/>',
  book: '<path d="M12 6.5C10 5 7.5 4.6 4.5 5v13c3-.4 5.5 0 7.5 1.5 2-1.5 4.5-1.9 7.5-1.5V5c-3-.4-5.5 0-7.5 1.5z"/><path d="M12 6.5v13"/>',
  file: '<path d="M6 3.5h8l4 4V20.5H6z"/><path d="M14 3.5v4h4"/>',
  markdown: '<rect x="3" y="6" width="18" height="12" rx="2"/><path d="M6.5 15v-6l2.5 3 2.5-3v6"/><path d="M15.5 9v6"/><path d="M13.5 13l2 2 2-2"/>',
  text: '<path d="M5 6h14"/><path d="M5 10.5h14"/><path d="M5 15h9"/><path d="M5 19h6"/>',
  trash: '<path d="M4.5 6.5h15"/><path d="M9 6.5V4.5h6v2"/><path d="M6.5 6.5l1 13h9l1-13"/><path d="M10 10.5v5.5"/><path d="M14 10.5v5.5"/>',
  play: '<path d="M7 5.5v13l11-6.5z"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  select:
    '<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M8.5 12.2l2.4 2.4 4.6-4.8"/>',
  share:
    '<circle cx="18" cy="5.5" r="2.5"/><circle cx="6" cy="12" r="2.5"/><circle cx="18" cy="18.5" r="2.5"/><path d="M8.25 10.75l7.5-4"/><path d="M8.25 13.25l7.5 4"/>',
  alert: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V13"/><path d="M12 16.5h.01"/>',
  edit: '<path d="M14.5 5.5l4 4L8 20H4v-4z"/><path d="M12.5 7.5l4 4"/>',
  home: '<path d="M4.5 10.5L12 4l7.5 6.5"/><path d="M6.5 9v10.5h11V9"/>',
  clock: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7v5l3.5 2"/>',
  sidebar: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M9.5 4.5v15"/>',
  zoomIn: '<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/><path d="M11 8.5v5"/><path d="M8.5 11h5"/>',
  zoomOut: '<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/><path d="M8.5 11h5"/>',
  minus: '<path d="M5 12h14"/>',
  bookmark: '<path d="M6.5 4.5h11v15L12 15.9 6.5 19.5z"/>',
  bookmarkFilled: '<path d="M6.5 4.5h11v15L12 15.9 6.5 19.5z" fill="currentColor"/>',
  folder:
    '<path d="M3.5 7.5a2 2 0 0 1 2-2h3.3l2 2.2h7.7a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
  folderPlus:
    '<path d="M3.5 7.5a2 2 0 0 1 2-2h3.3l2 2.2h7.7a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/><path d="M12 11.2v4.4"/><path d="M9.8 13.4h4.4"/>',
  dots: '<circle cx="5.5" cy="12" r="1.1" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.1" fill="currentColor" stroke="none"/><circle cx="18.5" cy="12" r="1.1" fill="currentColor" stroke="none"/>',
  download: '<path d="M12 4v11"/><path d="M7.5 10.5L12 15l4.5-4.5"/><path d="M5 19.5h14"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6.5a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>',
  glasses:
    '<circle cx="7" cy="14" r="3.5"/><circle cx="17" cy="14" r="3.5"/><path d="M10.5 14c.4-.6.9-.9 1.5-.9s1.1.3 1.5.9"/><path d="M3.5 12.5L5.5 8"/><path d="M20.5 12.5L18.5 8"/>',
} as const;

export type IconName = keyof typeof ICONS;
