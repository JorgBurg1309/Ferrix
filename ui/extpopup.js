/* SPDX-License-Identifier: GPL-3.0-or-later */
(() => {
  if (window.top !== window) return;
  const page = __PAGE__;
  const tabs = window.chrome && chrome.tabs;
  if (tabs && tabs.query) {
    const query = tabs.query.bind(tabs);
    // "The active tab" is the page the pop-up was opened over.
    const ask = async (q) => {
      if (q && q.active) {
        const found = (await query({})).filter((t) => t.url === page || t.pendingUrl === page);
        if (found.length) return found.slice(-1);
      }
      return query(q || {});
    };
    tabs.query = (q, done) => { const p = ask(q); if (done) p.then(done); else return p; };
  }
  let last = "";
  const size = () => {
    const b = document.body, d = document.documentElement;
    if (!b) return;
    const w = Math.max(b.offsetWidth, d.scrollWidth > innerWidth ? d.scrollWidth : 0);
    const h = Math.max(b.offsetHeight, d.scrollHeight > innerHeight ? d.scrollHeight : 0);
    if (w && h && w + "x" + h !== last) { last = w + "x" + h; window.ipc.postMessage(JSON.stringify({ cmd: "popupSize", w, h })); }
  };
  addEventListener("DOMContentLoaded", () => { new ResizeObserver(size).observe(document.body); size(); });
  addEventListener("load", size);
})();
