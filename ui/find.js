/* SPDX-License-Identifier: GPL-3.0-or-later */
    // ---- find.js: find-in-page, spliced into content.js ----
    // Highlights use the CSS Custom Highlight API, so the page DOM is not modified
    // (apart from one <style> element for the highlight colours).
    const find = { query: "", index: -1, count: 0 };
    let findStyle = null;
    const hasHighlights = typeof CSS !== "undefined" && CSS.highlights && typeof Highlight !== "undefined";

    const ensureStyle = () => {
      if (findStyle && findStyle.isConnected) return;
      findStyle = document.createElement("style");
      findStyle.textContent =
        "::highlight(rb-find){background-color:{{--find-match}};color:{{--find-text}}}" +
        "::highlight(rb-find-active){background-color:{{--find-active}};color:{{--find-text}}}";
      (document.head || document.documentElement).appendChild(findStyle);
    };

    const collect = (query) => {
      const ranges = [];
      if (!query || !document.body) return ranges;
      const q = query.toLocaleLowerCase();
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, {
        acceptNode(n) {
          const p = n.parentElement;
          if (!p || !n.nodeValue || !n.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
          const tag = p.tagName;
          if (tag === "SCRIPT" || tag === "STYLE" || tag === "NOSCRIPT" || tag === "TEMPLATE") return NodeFilter.FILTER_REJECT;
          if (p.checkVisibility && !p.checkVisibility()) return NodeFilter.FILTER_REJECT;
          return NodeFilter.FILTER_ACCEPT;
        },
      });
      let node;
      while ((node = walker.nextNode())) {
        const text = node.nodeValue.toLocaleLowerCase();
        let i = 0;
        while ((i = text.indexOf(q, i)) !== -1) {
          const r = document.createRange();
          r.setStart(node, i);
          r.setEnd(node, i + q.length);
          ranges.push(r);
          i += q.length;
        }
      }
      return ranges;
    };

    const clearFind = () => {
      if (hasHighlights) {
        CSS.highlights.delete("rb-find");
        CSS.highlights.delete("rb-find-active");
      }
      find.query = "";
      find.index = -1;
      find.count = 0;
    };

    // Index of the first match at or below the top of the viewport.
    const firstVisible = (ranges) => {
      for (let i = 0; i < ranges.length; i++) {
        if (ranges[i].getBoundingClientRect().bottom >= 0) return i;
      }
      return 0;
    };

    const runFind = (query, forward, incremental) => {
      if (!query) {
        clearFind();
        send({ cmd: "findResult", count: 0, index: 0 });
        return;
      }
      const ranges = collect(query);
      const n = ranges.length;
      if (query !== find.query) {
        find.index = n ? firstVisible(ranges) : -1;
      } else if (!incremental && n) {
        find.index = forward ? (find.index + 1) % n : (find.index - 1 + n) % n;
      } else if (find.index >= n) {
        find.index = n - 1;
      }
      find.query = query;
      find.count = n;
      if (hasHighlights) {
        ensureStyle();
        CSS.highlights.set("rb-find", new Highlight(...ranges));
        if (n) CSS.highlights.set("rb-find-active", new Highlight(ranges[find.index]));
        else CSS.highlights.delete("rb-find-active");
      } else if (n) {
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(ranges[find.index]);
      }
      if (n) {
        const el = ranges[find.index].startContainer.parentElement;
        if (el) el.scrollIntoView({ block: "center", inline: "nearest" });
      }
      send({ cmd: "findResult", count: n, index: Math.max(find.index, 0) });
    };

    Object.defineProperty(window, "__rbFind", { value: runFind, writable: false, configurable: false });
    Object.defineProperty(window, "__rbFindClear", { value: clearFind, writable: false, configurable: false });
