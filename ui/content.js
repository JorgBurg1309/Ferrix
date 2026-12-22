/* SPDX-License-Identifier: GPL-3.0-or-later */
  // ---- content.js: spliced into shortcuts.js for web page webviews ----
  // The certificate warning page's "continue" link (the app checks the tab shows it).
  window.__rbProceed = (url) => send({ cmd: "certProceed", url });
  // The HTTPS-only page's "continue to the site" (http) button.
  window.__rbHttp = (url) => send({ cmd: "httpProceed", url });
  // The engine error page's "Try again in Servo" button.
  window.__rbServo = (url) => send({ cmd: "retryInServo", url });
  if (window.top === window && location.origin === "https://chromewebstore.google.com") {
    // The store's "Add to Chrome" button: Ferrix adds the extension itself (extension_store.rs). By
    // the button's internal name: its text is in the store's language.
    window.addEventListener("click", (e) => {
      if (!e.isTrusted || !e.target.closest || !e.target.closest('button[jsname="wQO0od"]')) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      send({ cmd: "storeAdd" });
    }, true);
  }
  if (window.top === window) {
    // Element hiding of the ad blocker (the app answers with a <style> for this site).
    send({ cmd: "hidingCss" });
    const pickFavicon = () => {
      let best = null;
      for (const l of document.querySelectorAll("link[rel]")) {
        const rel = (l.getAttribute("rel") || "").toLowerCase().split(/\s+/);
        if (!l.href || l.href === "data:,") continue;
        if (rel.includes("icon")) return l.href;
        if (!best && rel.includes("apple-touch-icon")) best = l.href;
      }
      return best;
    };
    let last = "";
    const report = () => {
      const info = { cmd: "pageInfo", url: location.href, title: document.title, favicon: pickFavicon() };
      const key = info.url + "\n" + info.title + "\n" + info.favicon;
      if (key === last) return;
      last = key;
      send(info);
    };
    document.addEventListener("DOMContentLoaded", report);
    window.addEventListener("load", report);
    window.addEventListener("popstate", () => setTimeout(report, 0));
    window.addEventListener("hashchange", () => setTimeout(report, 0));
    for (const m of ["pushState", "replaceState"]) {
      const orig = history[m];
      history[m] = function (...args) {
        const r = orig.apply(this, args);
        setTimeout(report, 0);
        return r;
      };
    }
    // Ctrl+wheel zoom goes through the browser so the zoom level stays in sync.
    window.addEventListener("wheel", (e) => {
      if (e.ctrlKey) {
        e.preventDefault();
        send({ cmd: "shortcut", name: e.deltaY < 0 ? "zoomIn" : "zoomOut" });
      }
    }, { passive: false, capture: true });

    // Does the page look like an article? (Paragraph text outside navigation; the same
    // idea as other browsers' reader check.) Checked after load and once more later.
    const readerCheck = () => {
      if (!/^https?:$/.test(location.protocol)) return;
      let score = 0;
      for (const p of document.querySelectorAll("p, pre, article div")) {
        if (p.closest("nav,aside,footer,header,form,[role=navigation]")) continue;
        if (p.tagName === "DIV" && p.querySelector("p, div")) continue;
        const len = (p.textContent || "").trim().length;
        if (len < 140) continue;
        score += Math.sqrt(len - 140);
        if (score > 20) { send({ cmd: "readerable", value: true }); return; }
      }
    };
    window.addEventListener("load", () => { setTimeout(readerCheck, 300); setTimeout(readerCheck, 2500); });

    /*@@FIND@@*/
  }
  // Memory saver: a page with typed, unsent form input is never put to sleep. Only the user's own
  // typing counts (isTrusted); sending the form, or a new page, clears it.
  {
    let dirty = false;
    const editable = (el) => el && (el.isContentEditable || (el.matches && el.matches("textarea, select, input:not([type=search]):not([type=button]):not([type=submit]):not([type=reset]):not([type=hidden])")));
    document.addEventListener("input", (e) => {
      if (dirty || !e.isTrusted || !editable(e.target)) return;
      dirty = true;
      send({ cmd: "formDirty", dirty: true });
    }, true);
    document.addEventListener("submit", () => {
      if (!dirty) return;
      dirty = false;
      send({ cmd: "formDirty", dirty: false });
    }, true);
  }
