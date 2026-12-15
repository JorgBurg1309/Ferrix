// Shared helpers for internal rustsurf:// pages.
const rb = {
  send(msg) { window.ipc.postMessage(JSON.stringify(msg)); },
  handlers: {},
  on(type, fn) { rb.handlers[type] = fn; },
  esc(s) { return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c])); },
  globe: '<svg class="fav" viewBox="0 0 24 24" style="fill:none;stroke:currentColor;stroke-width:1.6;color:var(--muted)"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/></svg>',
  favicon(url) {
    return url ? '<img class="fav" src="' + rb.esc(url) + '" onerror="this.outerHTML=rb.globe">' : rb.globe;
  },
  fmtTime(ms) { return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }); },
  fmtDay(ms) {
    const d = new Date(ms), today = new Date();
    const y = new Date(); y.setDate(today.getDate() - 1);
    const same = (a, b) => a.toDateString() === b.toDateString();
    const label = d.toLocaleDateString([], { weekday: "long", year: "numeric", month: "long", day: "numeric" });
    if (same(d, today)) return "Today - " + label;
    if (same(d, y)) return "Yesterday - " + label;
    return label;
  },
  debounce(fn, ms) { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; },
};
// Rust calls this with {type, ...}.
window.rbReceive = (msg) => {
  if (msg.theme) {
    document.documentElement.classList.toggle("dark", msg.theme === "dark");
    document.documentElement.classList.toggle("light", msg.theme === "light");
    document.documentElement.classList.toggle("private", msg.theme === "private");
  }
  const h = rb.handlers[msg.type];
  if (h) h(msg);
};

// Tab icon for each internal page (stroke icons in Chrome's blue; readable on light and dark tabs).
(() => {
  const paths = {
    history: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    bookmarks: '<path d="M12 3l2.7 5.6 6.1.8-4.5 4.2 1.1 6.1L12 16.8 6.6 19.7l1.1-6.1-4.5-4.2 6.1-.8z"/>',
    downloads: '<path d="M12 4v11M7 10l5 5 5-5M5 20h14"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1"/>',
    shortcuts: '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>',
  };
  const page = location.hostname.replace(/^rustsurf\./, "");
  if (!paths[page]) return;
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#1a73e8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">' + paths[page] + "</svg>";
  const link = document.createElement("link");
  link.rel = "icon";
  link.href = "data:image/svg+xml," + encodeURIComponent(svg);
  document.head.appendChild(link);
})();
