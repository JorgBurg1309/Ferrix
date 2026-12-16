// Shared helpers for internal ferrix:// pages.
const rb = {
  send(msg) { window.ipc.postMessage(JSON.stringify(msg)); },
  handlers: {},
  on(type, fn) { rb.handlers[type] = fn; },
  esc(s) { return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c])); },
  globe: fxIcon("globe", 16, "fav muted"),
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
  /** Shared empty state: icon, title, hint (theme.css .empty-state). */
  empty(icon, title, hint) {
    return '<div class="empty-state">' + fxIcon(icon, 32) + "<b>" + rb.esc(title) + "</b>" + (hint ? "<span>" + rb.esc(hint) + "</span>" : "") + "</div>";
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

// Shared page chrome: icon placeholders, the Ferrix mark in the page header, and a
// two-tone (copper + teal) tab icon for each internal page.
(() => {
  const page = location.hostname.replace(/^ferrix\./, "");
  const names = { history: "history", bookmarks: "bookmarks", downloads: "download", settings: "settings", shortcuts: "keyboard", extensions: "extension", engines: "code" };
  if (names[page]) {
    // Brand colors come from theme.css (an icon data URL cannot use CSS variables).
    const css = getComputedStyle(document.documentElement);
    const copper = css.getPropertyValue("--brand-copper").trim(), teal = css.getPropertyValue("--brand-teal").trim();
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="' + copper + '" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">' +
      '<rect x="1" y="1" width="22" height="22" rx="6" fill="' + teal + '" stroke="none" opacity="0.16"/>' +
      FX_ICONS[names[page]] + "</svg>";
    const link = document.createElement("link");
    link.rel = "icon";
    link.href = "data:image/svg+xml," + encodeURIComponent(svg);
    document.head.appendChild(link);
  } else if (page === "newtab") {
    const link = document.createElement("link");
    link.rel = "icon";
    link.href = "/_rb/logo.svg";
    document.head.appendChild(link);
  }
  const ready = () => {
    fxIcons();
    const h = document.querySelector("header.top");
    if (h && !h.querySelector(".mark")) {
      const m = document.createElement("img");
      m.className = "mark";
      m.src = "/_rb/logo.svg";
      m.alt = "";
      h.prepend(m);
    }
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", ready);
  else ready();
})();

// Settings-style rows (.set): name each control after the row's title and describe it with the
// row's help text, for screen readers. Rows added later (lists) are handled when they appear.
(() => {
  let n = 0;
  const label = (root) => root.querySelectorAll(".set").forEach((row) => {
    const title = row.querySelector(".label");
    if (!title) return;
    if (!title.id) title.id = "set-label-" + (++n);
    if (!title.dataset.named) {
      title.dataset.named = "1";
      // The title is the label's own text, without the help text under it.
      const name = document.createElement("span");
      name.id = title.id + "-name";
      const first = title.firstChild;
      if (first && first.nodeType === 3 && first.textContent.trim()) {
        title.insertBefore(name, first);
        name.appendChild(first);
      }
    }
    const nameId = document.getElementById(title.id + "-name") ? title.id + "-name" : title.id;
    const help = title.querySelector(".muted");
    if (help && !help.id) help.id = title.id + "-help";
    row.querySelectorAll("input, select, textarea").forEach((c) => {
      if (c.getAttribute("aria-label") || c.getAttribute("aria-labelledby") || (c.labels && c.labels.length) || c.closest("label")) return;
      c.setAttribute("aria-labelledby", nameId);
      if (help) c.setAttribute("aria-describedby", help.id);
    });
  });
  const run = () => label(document);
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", run); else run();
})();
