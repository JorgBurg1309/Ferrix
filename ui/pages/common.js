/* SPDX-License-Identifier: GPL-3.0-or-later */
// Shared helpers for internal ferrix:// pages.

// Engine fixes are keyed on this class (theme.css, ENGINE_COMPAT.md).
if (/\bServo\//.test(navigator.userAgent)) document.documentElement.classList.add("servo");

// The bridge to Rust is the same on both engines: rb.send / window.ipc.postMessage out,
// window.rbReceive in. WebView2 provides window.ipc; in Servo each message is a request to
// /_rb/ipc on the page's own host, which Ferrix answers itself (servo_engine.rs). Requests go
// out at once, several at a time; the page's first data does not use it at all (fxInitial).
if (!window.ipc) {
  window.ipc = {
    postMessage(s) { fetch("/_rb/ipc?m=" + encodeURIComponent(s), { cache: "no-store" }).catch(() => {}); },
  };
}
// The answers to the page's first requests, put into the document by Ferrix (Servo:
// internal_pages::servo_document): [{req, replies}]. rb.send answers a matching request from here.
const fxInitial = (() => {
  const el = document.getElementById("initial-data");
  try { return el ? JSON.parse(el.textContent) : []; } catch (_) { return []; }
})();
// :focus-within for engines without it (Servo): the class focus-within on the focused element's
// ancestors (common.css and the pages pair each :focus-within rule with a .focus-within one).
document.addEventListener("focusin", (e) => { for (let n = e.target; n && n.classList; n = n.parentElement) n.classList.add("focus-within"); });
document.addEventListener("focusout", (e) => { for (let n = e.target; n && n.classList; n = n.parentElement) n.classList.remove("focus-within"); });

const rb = {
  send(msg) {
    const same = (e) => e.req.cmd === msg.cmd && Object.keys(msg).every((k) => JSON.stringify(msg[k]) === JSON.stringify(e.req[k]));
    const i = fxInitial.findIndex(same);
    if (i >= 0) {
      const [e] = fxInitial.splice(i, 1);
      e.replies.forEach((r) => window.rbReceive(r));
      return;
    }
    window.ipc.postMessage(JSON.stringify(msg));
  },
  handlers: {},
  on(type, fn) { rb.handlers[type] = fn; },
  esc(s) { return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c])); },
  /** The site's icon, or its letter favicon (`size` px, default 20 in list rows). */
  favicon(icon, pageUrl, title, size) {
    return fxFav(icon && !/^http:\/\/ferrix\./.test(icon) ? icon : "", pageUrl, title, size || 20);
  },
  /** Host of a URL without "www." (the muted domain in list rows). */
  host(url) { try { const u = new URL(url); return u.host.replace(/^www\./, "") + (u.protocol === "file:" ? u.pathname : ""); } catch (_) { return url || ""; } },
  /** Dates and numbers in the browser's language (Servo's default would be the Windows region). */
  locale: navigator.language || "en-US",
  fmtTime(ms) { return new Date(ms).toLocaleTimeString(rb.locale, { hour: "2-digit", minute: "2-digit" }); },
  fmtDay(ms) {
    const d = new Date(ms), today = new Date();
    const y = new Date(); y.setDate(today.getDate() - 1);
    const same = (a, b) => a.toDateString() === b.toDateString();
    const label = d.toLocaleDateString(rb.locale, { weekday: "long", day: "numeric", month: "long",
      year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
    if (same(d, today)) return "Today \u00b7 " + label;
    if (same(d, y)) return "Yesterday \u00b7 " + label;
    return label;
  },
  /** Shared empty state: icon, title, hint (theme.css .empty-state). */
  empty(icon, title, hint) {
    return '<div class="empty-state">' + fxIcon(icon, 32) + "<b>" + rb.esc(title) + "</b>" + (hint ? "<span>" + rb.esc(hint) + "</span>" : "") + "</div>";
  },
  debounce(fn, ms) { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; },
};
// Rust calls this with {type, ...}.
const fxTheme = (theme) => {
  document.documentElement.classList.toggle("dark", theme === "dark");
  document.documentElement.classList.toggle("light", theme === "light");
  document.documentElement.classList.toggle("private", theme === "private");
};
let fxDrawn = false;
window.rbReceive = (msg) => {
  if (msg.theme) {
    fxTheme(msg.theme);
    if (rb.tintIcons) rb.tintIcons();
  }
  const h = rb.handlers[msg.type];
  if (h) h(msg);
  // The page has drawn its first data once the frame after this one starts: report when that
  // was (ms since 1970), for the timing of pages in both engines (tools/page_timing.py).
  if (!fxDrawn) {
    fxDrawn = true;
    requestAnimationFrame(() => requestAnimationFrame(() => rb.send({ cmd: "pageDrawn", at: Date.now() })));
  }
};
// The theme of the first data at once, before anything is drawn.
if (fxInitial[0] && fxInitial[0].replies[0] && fxInitial[0].replies[0].theme) fxTheme(fxInitial[0].replies[0].theme);

// Shared page chrome: icon placeholders and a copper line tab icon for each internal page.
(() => {
  const page = location.hostname.replace(/^ferrix\./, "");
  const names = { history: "history", bookmarks: "bookmarks", downloads: "download", settings: "settings", shortcuts: "keyboard", extensions: "extension", engines: "code" };
  if (names[page]) {
    // Brand colors come from theme.css (an icon data URL cannot use CSS variables).
    const css = getComputedStyle(document.documentElement);
    const copper = css.getPropertyValue("--accent").trim();
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="' + copper + '" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">' +
      FX_ICONS[names[page]] + "</svg>";
    const link = document.createElement("link");
    link.rel = "icon";
    link.href = "data:image/svg+xml," + encodeURIComponent(svg);
    document.head.appendChild(link);
  } else if (page === "newtab" && !document.documentElement.classList.contains("servo")) {
    // (Servo shows no SVG icons; the toolbar draws the tab's icon for Ferrix pages.)
    const link = document.createElement("link");
    link.rel = "icon";
    link.href = "/_rb/logo-small.svg";
    document.head.appendChild(link);
  }
  // The Ferrix logo on whole device pixels (a fractional position resamples its edges into a
  // light fringe): shift it by under a device pixel with relative positioning, never a transform.
  const snapLogos = () => {
    const dpr = devicePixelRatio || 1;
    const els = document.querySelectorAll('img[src^="/_rb/logo"], img[data-logo]');
    for (const el of els) { el.style.position = "relative"; el.style.left = el.style.top = "0px"; }
    for (const el of els) {
      const r = el.getBoundingClientRect();
      el.style.left = (Math.round(r.left * dpr) / dpr - r.left) + "px";
      el.style.top = (Math.round(r.top * dpr) / dpr - r.top) + "px";
    }
  };
  const ready = () => { fxIcons(); snapLogos(); };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", ready);
  else ready();
  addEventListener("load", snapLogos);
  addEventListener("resize", snapLogos);
  document.fonts && document.fonts.ready.then(snapLogos);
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

// Custom selects (DESIGN.md §13): every <select> gets a .select button with a chevron that opens
// a .listbox; the select stays in the page (hidden) and keeps the value and the change event.
(() => {
  const CHEV = fxIcon("down", 14);
  const desc = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value");
  let open = null; // { sel, btn, box, active }
  const label = (sel) => { const o = sel.options[sel.selectedIndex]; return o ? o.textContent : ""; };
  const sync = (sel) => {
    const btn = sel._fxBtn;
    if (!btn) return;
    btn.querySelector(".v").textContent = label(sel);
    btn.disabled = sel.disabled;
    btn.hidden = sel.hidden;
    for (const a of ["aria-label", "aria-labelledby", "aria-describedby", "title"]) {
      if (sel.hasAttribute(a)) btn.setAttribute(a, sel.getAttribute(a));
    }
  };
  function close(focus) {
    if (!open) return;
    open.box.remove();
    open.btn.setAttribute("aria-expanded", "false");
    if (focus) open.btn.focus();
    open = null;
  }
  function choose(i) {
    const { sel } = open;
    close(true);
    if (sel.selectedIndex === i) return;
    sel.selectedIndex = i;
    sync(sel);
    sel.dispatchEvent(new Event("change", { bubbles: true }));
  }
  function setActive(i) {
    const opts = open.box.children;
    if (!opts.length) return;
    open.active = (i + opts.length) % opts.length;
    [...opts].forEach((o, j) => o.classList.toggle("active", j === open.active));
    open.btn.setAttribute("aria-activedescendant", opts[open.active].id);
    opts[open.active].scrollIntoView({ block: "nearest" });
  }
  function show(sel) {
    close();
    const btn = sel._fxBtn;
    const box = document.createElement("div");
    box.className = "listbox";
    box.id = "fx-lb";
    box.setAttribute("role", "listbox");
    box.innerHTML = [...sel.options].map((o, i) => '<div role="option" id="fx-lb-' + i + '" data-i="' + i + '" aria-selected="' + (i === sel.selectedIndex) + '">' +
      rb.esc(o.textContent) + (i === sel.selectedIndex ? fxIcon("check", 16) : "") + "</div>").join("");
    document.body.appendChild(box);
    const r = btn.getBoundingClientRect();
    box.style.minWidth = r.width + "px";
    const below = window.innerHeight - r.bottom > box.offsetHeight + 8;
    box.style.left = Math.min(r.left, window.innerWidth - box.offsetWidth - 8) + window.scrollX + "px";
    box.style.top = (below ? r.bottom + 4 : r.top - box.offsetHeight - 4) + window.scrollY + "px";
    btn.setAttribute("aria-expanded", "true");
    btn.setAttribute("aria-controls", "fx-lb");
    open = { sel, btn, box, active: sel.selectedIndex };
    setActive(Math.max(0, sel.selectedIndex));
    box.addEventListener("mousedown", (e) => e.preventDefault());
    box.addEventListener("click", (e) => { const o = e.target.closest("[role=option]"); if (o) choose(Number(o.dataset.i)); });
  }
  function enhance(sel) {
    if (sel._fxBtn || sel.multiple || sel.dataset.native != null) return;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "select";
    btn.setAttribute("aria-haspopup", "listbox");
    btn.setAttribute("aria-expanded", "false");
    btn.innerHTML = '<span class="v"></span>' + CHEV;
    sel._fxBtn = btn;
    sel.classList.add("fx-native");
    sel.tabIndex = -1;
    sel.after(btn);
    // Value set from script: keep the button's text in step.
    Object.defineProperty(sel, "value", { get() { return desc.get.call(this); }, set(v) { desc.set.call(this, v); sync(this); } });
    new MutationObserver(() => sync(sel)).observe(sel, { childList: true, subtree: true, attributes: true });
    btn.addEventListener("click", () => (open && open.sel === sel ? close(true) : show(sel)));
    btn.addEventListener("blur", () => setTimeout(() => { if (open && open.sel === sel) close(); }, 0));
    btn.addEventListener("keydown", (e) => {
      if (!open || open.sel !== sel) {
        if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) { e.preventDefault(); show(sel); }
        return;
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); setActive(open.active + (e.key === "ArrowDown" ? 1 : -1)); }
      else if (e.key === "Home" || e.key === "End") { e.preventDefault(); setActive(e.key === "Home" ? 0 : -1); }
      else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); choose(open.active); }
      else if (e.key === "Escape") { e.preventDefault(); close(true); }
      else if (e.key === "Tab") close();
    });
    sync(sel);
  }
  const scan = (root) => root.querySelectorAll && root.querySelectorAll("select").forEach(enhance);
  const run = () => {
    scan(document);
    new MutationObserver((ms) => ms.forEach((m) => m.addedNodes.forEach((n) => {
      if (n.nodeType !== 1) return;
      if (n.tagName === "SELECT") enhance(n); else scan(n);
    }))).observe(document.body, { childList: true, subtree: true });
    window.addEventListener("resize", () => close());
    window.addEventListener("scroll", () => close(), { passive: true });
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", run); else run();
})();

/** Segmented control from a container of buttons with data-value: arrow keys move the choice.
 *  `onChange(value)` runs on a pick; returns a setter for the current value. */
rb.segmented = (el, onChange) => {
  const btns = [...el.querySelectorAll("button[data-value]")];
  el.setAttribute("role", "radiogroup");
  const set = (v) => btns.forEach((b) => { const on = b.dataset.value === String(v); b.setAttribute("role", "radio"); b.setAttribute("aria-checked", on); b.tabIndex = on ? 0 : -1; });
  btns.forEach((b, i) => {
    b.type = "button";
    b.addEventListener("click", () => { set(b.dataset.value); onChange(b.dataset.value); });
    b.addEventListener("keydown", (e) => {
      const d = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
      if (!d) return;
      e.preventDefault();
      const n = btns[(i + d + btns.length) % btns.length];
      n.focus(); n.click();
    });
  });
  return set;
};

// Servo draws inline SVG icons without CSS, so stroke="currentColor" comes out black: give each
// icon its color as a value (again when the theme changes or icons are added).
rb.tintIcons = () => {
  if (!document.documentElement.classList.contains("servo")) return;
  for (const svg of document.querySelectorAll("svg.fx-icon")) {
    const c = getComputedStyle(svg).color;
    if (svg.getAttribute("stroke") !== c) svg.setAttribute("stroke", c);
  }
};

// Toggles: put the drawn switch after every input.toggle (see common.css), also in lists built later.
rb.toggles = (root) => {
  for (const t of (root || document).querySelectorAll("input.toggle:not([data-ui])")) {
    t.dataset.ui = "1";
    const box = document.createElement("span");
    box.className = "toggle-box";
    t.replaceWith(box);
    const ui = document.createElement("span");
    ui.className = "toggle-ui";
    ui.setAttribute("aria-hidden", "true");
    box.append(t, ui);
  }
};

// Fold a list row away, then run `then` (at once when animations are off).
rb.leave = (row, then) => {
  const ms = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dur-slow")) || 0;
  row.style.setProperty("--leave-h", row.offsetHeight + "px");
  row.classList.add("leaving");
  setTimeout(then, ms);
};

// When the page has started: toggles, the autofocus field (Servo does not focus it), and tell Rust
// the engine and the bridge work (a Servo tab falls back to WebView2 otherwise).
const fxStart = () => {
  rb.toggles();
  rb.tintIcons();
  new MutationObserver(() => { rb.toggles(); rb.tintIcons(); }).observe(document.body, { childList: true, subtree: true });
  const af = document.querySelector("[autofocus]");
  if (af && document.activeElement === document.body) af.focus();
  rb.send({ cmd: "pageReady" });
};
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", fxStart);
else fxStart();
