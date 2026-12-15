// Shared helpers for internal rb:// pages.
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
