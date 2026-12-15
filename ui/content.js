  // ---- content.js: spliced into shortcuts.js for web page webviews ----
  // The certificate warning page's "continue" link (the app checks the tab shows it).
  window.__rbProceed = (url) => send({ cmd: "certProceed", url });
  // The HTTPS-only page's "continue to the site" (http) button.
  window.__rbHttp = (url) => send({ cmd: "httpProceed", url });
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

    /*@@FIND@@*/
  }
