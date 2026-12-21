/* SPDX-License-Identifier: GPL-3.0-or-later */
// Ferrix icon set (DESIGN.md §7): line icons on a 24×24 grid, 1.8px stroke, round caps
// and joins, drawn in currentColor. Shared by the window UI, the menu and internal pages.
const FX_ICONS = {
  back: '<path d="M19 12H5.5M11 6l-6 6 6 6"/>',
  forward: '<path d="M5 12h13.5M13 6l6 6-6 6"/>',
  reload: '<path d="M19.5 12.5a7.5 7.5 0 1 1-2.2-5.8"/><path d="M19.5 4.5v4h-4"/>',
  stop: '<path d="M7 7l10 10M17 7L7 17"/>',
  home: '<path d="M4 10.5L12 4l8 6.5"/><path d="M6 9v10.5h4.5V15h3v4.5H18V9"/>',
  star: '<path d="M12 3.8l2.5 5.1 5.6.8-4 3.9 1 5.6L12 16.6l-5.1 2.6 1-5.6-4-3.9 5.6-.8z"/>',
  download: '<path d="M12 4v11M7.5 10.5L12 15l4.5-4.5"/><path d="M5 19.5h14"/>',
  // Menu: three bars of decreasing length (Ferrix's own menu glyph).
  menu: '<path d="M4.5 7h15M4.5 12h11M4.5 17h7"/>',
  plus: '<path d="M12 5.5v13M5.5 12h13"/>',
  close: '<path d="M7 7l10 10M17 7L7 17"/>',
  lock: '<rect x="5.5" y="10.5" width="13" height="9.5" rx="2"/><path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5"/>',
  warn: '<path d="M12 4l9 15.5H3z"/><path d="M12 10v4.5M12 17.2v.1"/>',
  info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.8v.1"/>',
  search: '<circle cx="10.8" cy="10.8" r="6.3"/><path d="M15.5 15.5L20 20"/>',
  globe: '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.8 2.6 2.8 14.4 0 17M12 3.5c-2.8 2.6-2.8 14.4 0 17"/>',
  // Internal page: the Ferrix hexagon outline.
  ferrix: '<path d="M8 4.2h8l4.2 7.8L16 19.8H8L3.8 12z"/><path d="M10 15.5v-7h4.5M10 12h3.5"/>',
  private: '<path d="M3.5 10.5c2.2-1 5-1.5 8.5-1.5s6.3.5 8.5 1.5"/><path d="M6.5 9.5l1.6-4.2h7.8l1.6 4.2"/><circle cx="7.8" cy="15.5" r="2.8"/><circle cx="16.2" cy="15.5" r="2.8"/><path d="M10.6 15.3c.9-.5 1.9-.5 2.8 0"/>',
  history: '<path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3"/><path d="M4.5 4.5v3.8h3.8"/><path d="M12 8v4.3l2.8 1.8"/>',
  bookmarks: '<path d="M7 4h10v16l-5-3.6L7 20z"/>',
  settings: '<path d="M4 7h8.5M16.5 7H20M4 12h2.5M10.5 12H20M4 17h10.5M18.5 17H20"/><circle cx="14.5" cy="7" r="2"/><circle cx="8.5" cy="12" r="2"/><circle cx="16.5" cy="17" r="2"/>',
  shortcuts: '<rect x="3" y="6.5" width="18" height="11" rx="2.5"/><path d="M7 10.5h.1M10.3 10.5h.1M13.6 10.5h.1M17 10.5h.1M8 14h8"/>',
  grip: '<path d="M9 6.5h.1M15 6.5h.1M9 12h.1M15 12h.1M9 17.5h.1M15 17.5h.1" stroke-width="2.6"/>',
  pin: '<path d="M9.5 4h5l-.8 5.2 3.3 3.3H7l3.3-3.3z"/><path d="M12 12.5V20"/>',
  volume: '<path d="M4.5 9.5h3l4.5-4v13l-4.5-4h-3z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
  volumeOff: '<path d="M4.5 9.5h3l4.5-4v13l-4.5-4h-3z"/><path d="M15.5 9.5l5 5M20.5 9.5l-5 5"/>',
  up: '<path d="M6.5 14.5L12 9l5.5 5.5"/>',
  down: '<path d="M6.5 9.5L12 15l5.5-5.5"/>',
  right: '<path d="M9.5 6.5L15 12l-5.5 5.5"/>',
  zoomIn: '<path d="M12 6v12M6 12h12"/>',
  zoomOut: '<path d="M6 12h12"/>',
  fullscreen: '<path d="M4.5 9V4.5H9M15 4.5h4.5V9M19.5 15v4.5H15M9 19.5H4.5V15"/>',
  print: '<path d="M7 9V4h10v5"/><rect x="4" y="9" width="16" height="7.5" rx="2"/><path d="M7.5 14h9v6h-9z"/>',
  window: '<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><path d="M3.5 9h17"/>',
  tabSearch: '<path d="M3.5 10V7.5A2.5 2.5 0 0 1 6 5h12a2.5 2.5 0 0 1 2.5 2.5v9A2.5 2.5 0 0 1 18 19h-6.5"/><path d="M3.5 9h17"/><circle cx="7" cy="15" r="3"/><path d="M9.2 17.2L11 19"/>',
  group: '<rect x="3" y="7" width="18" height="12" rx="3"/><path d="M7 7V5.5A1.5 1.5 0 0 1 8.5 4h7A1.5 1.5 0 0 1 17 5.5V7"/>',
  sidebar: '<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><path d="M9 5v14"/>',
  folder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.2h7a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
  file: '<path d="M7 3.5h6.5l4.5 4.5v12.5H7z"/><path d="M13.5 3.5V8H18"/>',
  pause: '<path d="M9 6.5v11M15 6.5v11"/>',
  play: '<path d="M8 5.5v13l10-6.5z"/>',
  edit: '<path d="M14.5 5.5l4 4L9 19H5v-4z"/>',
  external: '<path d="M13.5 4.5h6v6M19.5 4.5L11 13"/><path d="M17 14v5.5H4.5V7H10"/>',
  minimize: '<path d="M6 12h12"/>',
  maximize: '<rect x="6.5" y="6.5" width="11" height="11" rx="1.5"/>',
  restore: '<rect x="6" y="8.5" width="9.5" height="9.5" rx="1.5"/><path d="M8.5 6h8a1.5 1.5 0 0 1 1.5 1.5v8"/>',
  copy: '<rect x="8" y="8" width="11.5" height="11.5" rx="2"/><path d="M5.5 15.5h-1V4.5h11v1"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  sun: '<circle cx="12" cy="12" r="3.8"/><path d="M12 3v1.8M12 19.2V21M3 12h1.8M19.2 12H21M5.6 5.6l1.3 1.3M17.1 17.1l1.3 1.3M5.6 18.4l1.3-1.3M17.1 6.9l1.3-1.3"/>',
  moon: '<path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z"/>',
  keyboard: '<rect x="3" y="6.5" width="18" height="11" rx="2.5"/><path d="M7 10.5h.1M10.3 10.5h.1M13.6 10.5h.1M17 10.5h.1M8 14h8"/>',
  popupBlocked: '<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><path d="M3.5 9h17M9.5 12.5l5 5M14.5 12.5l-5 5"/>',
  mic: '<rect x="9" y="3.5" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v2.5"/>',
  camera: '<rect x="3" y="7" width="13" height="10" rx="2.5"/><path d="M16 10.5l5-3v9l-5-3"/>',
  location: '<path d="M12 21s-6.5-5.6-6.5-11a6.5 6.5 0 0 1 13 0c0 5.4-6.5 11-6.5 11z"/><circle cx="12" cy="10" r="2.3"/>',
  bell: '<path d="M6.5 16.5V11a5.5 5.5 0 0 1 11 0v5.5l1.5 1.5H5z"/><path d="M10 20.5a2.2 2.2 0 0 0 4 0"/>',
  // Reader view: an open book.
  reader: '<path d="M12 6.5C10.2 5.2 7.6 4.6 4 4.8v12.7c3.6-.2 6.2.4 8 1.7 1.8-1.3 4.4-1.9 8-1.7V4.8c-3.6-.2-6.2.4-8 1.7zM12 6.5v12.7"/>',
  extension: '<path d="M10 4.5a2 2 0 1 1 4 0V6h3.5A1.5 1.5 0 0 1 19 7.5V11h-1.5a2 2 0 1 0 0 4H19v3.5a1.5 1.5 0 0 1-1.5 1.5H14v-1.5a2 2 0 1 0-4 0V20H6.5A1.5 1.5 0 0 1 5 18.5V15h1.5a2 2 0 1 0 0-4H5V7.5A1.5 1.5 0 0 1 6.5 6H10z"/>',
  pip: '<rect x="3" y="5" width="18" height="14" rx="2.5"/><rect x="12" y="11.5" width="6" height="4.5" rx="1"/>',
  code: '<path d="M8.5 7.5L4 12l4.5 4.5M15.5 7.5L20 12l-4.5 4.5M13.2 5.5l-2.4 13"/>',
  // Bead, the blocker: a shield.
  bead: '<path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z"/>',
  link: '<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1.2 1.2"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1.2-1.2"/>',
  // Device sync: a phone and a laptop.
  phone: '<rect x="7" y="3.5" width="10" height="17" rx="2.5"/><path d="M11 17.5h2"/>',
  laptop: '<rect x="5" y="5.5" width="14" height="10" rx="1.5"/><path d="M3 18.5h18"/>',
};

/** SVG markup for an icon. `size` in px (default 18), `cls` extra class names. */
function fxIcon(name, size, cls) {
  const s = size || 18;
  return '<svg class="fx-icon' + (cls ? " " + cls : "") + '" width="' + s + '" height="' + s +
    '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
    (FX_ICONS[name] || "") + "</svg>";
}

/** The site part of a URL for letter favicons: host without "www.", or "" (no host). */
function fxHost(url) {
  try { return new URL(url).hostname.replace(/^www\./, ""); } catch (_) { return ""; }
}

/** Letter favicon (DESIGN.md §13): the first letter of the site's name (the title for hosts
 *  without one, like localhost or an IP address) on a tint that stays the same per domain. */
function fxLetter(url, title) {
  const host = fxHost(url);
  const labels = host.split(".").filter(Boolean);
  const named = labels.length > 1 && !/^[\d.]+$/.test(host) && !host.includes(":");
  let name = "";
  if (named) {
    name = labels[labels.length - 2];
    // co.uk, com.au, …: the label before.
    if (name.length <= 3 && labels.length > 2) name = labels[labels.length - 3];
  }
  const t = String(title || "").replace(/^https?:\/\/(www\.)?/, "");
  const letter = ((name || t || host || "?").match(/[\p{L}\p{N}]/u) || ["?"])[0].toUpperCase();
  let h = 0;
  for (const c of host || t) h = (h * 31 + c.codePointAt(0)) >>> 0;
  return { letter, tint: h % 8 };
}

/** A favicon of `size` px: the site's icon, or its letter favicon when it has none or the icon
 *  fails to load. `cls` extra class names. */
function fxFav(favicon, url, title, size, cls) {
  const l = fxLetter(url, title);
  const s = size || 16;
  const e = (v) => String(v).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  return '<span class="fav' + (favicon ? "" : " noimg") + (cls ? " " + cls : "") + '" style="--lf-size:' + s + "px;--lf-bg:var(--lf-" + l.tint +
    "-bg);--lf-fg:var(--lf-" + l.tint + '-fg)" aria-hidden="true">' +
    (favicon ? '<img alt="" src="' + e(favicon) + '" onerror="this.parentNode.classList.add(\'noimg\');this.remove()">' : "") +
    '<i class="lf">' + e(l.letter) + "</i></span>";
}

/** Fill every `<i data-icon="name" data-size="16">` placeholder in `root`. */
function fxIcons(root) {
  (root || document).querySelectorAll("i[data-icon]").forEach((el) => {
    el.outerHTML = fxIcon(el.dataset.icon, Number(el.dataset.size) || 18, el.className);
  });
}

/** Popups (`<body class="popover">`): tell the app how tall the content really is, so the popup
 *  window fits it exactly (it opens with an estimate). */
function fxFitPopup() {
  const b = document.body, h = b.style.height;
  b.style.height = "auto";
  const need = b.offsetHeight;
  b.style.height = h;
  window.ipc.postMessage(JSON.stringify({ cmd: "popupHeight", h: need }));
}

// Popups: the transparent margin around the panel (where its shadow is drawn) belongs to the popup
// webview, so a press there counts as a press outside the panel: the popup closes.
document.addEventListener("pointerdown", (e) => {
  const b = document.body;
  if (e.target !== document.documentElement || !b || !b.classList.contains("popover") || !window.ipc) return;
  window.ipc.postMessage(JSON.stringify({ cmd: b.classList.contains("manual") ? "omniHide" : "menuClose" }));
}, true);
