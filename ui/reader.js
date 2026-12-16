// Reader view: run in a web page on demand (F9 or the address bar button). Finds the
// article, shows it in a clean overlay (shadow DOM, so page styles do not leak in) and
// keeps the page underneath untouched; closing removes the overlay.
// The token and preference placeholders at the bottom are filled in by the app.
(function (TOKEN, PREFS) {
  const ipc = window.ipc;
  const send = (msg) => { msg.token = TOKEN; if (ipc && ipc.postMessage) ipc.postMessage(JSON.stringify(msg)); };
  if (window.__ferrixReader) { window.__ferrixReader.close(); return "closed"; }

  const NEGATIVE = /(^|[\s_-])(comment|comments|share|sharing|social|promo|related|sidebar|advert|ads?|sponsor|newsletter|subscribe|cookie|banner|popup|modal|footer|masthead|breadcrumb|pagination|widget|outbrain|taboola|references?|reflist|footnotes?|citations?|navbox|catlinks|toc|editsection|hatnote)([\s_-]|$)/i;
  const POSITIVE = /(^|[\s_-])(article|body|content|entry|main|page|post|story|text|blog)([\s_-]|$)/i;
  const DROP = "script,style,noscript,iframe,object,embed,form,input,button,select,textarea,nav,aside,footer,header,svg,canvas,template,dialog,[role=navigation],[role=complementary],[role=banner],[role=contentinfo],[aria-hidden=true],[hidden]";
  const textLen = (el) => (el.textContent || "").replace(/\s+/g, " ").trim().length;
  const linkDensity = (el) => {
    const total = textLen(el) || 1;
    let links = 0;
    for (const a of el.querySelectorAll("a")) links += textLen(a);
    return links / total;
  };
  // Length of the real paragraphs inside an element (not menus, link lists or captions).
  const proseLen = (el) => {
    let n = 0;
    for (const p of el.querySelectorAll("p, pre, blockquote")) {
      if (p.closest("nav,aside,footer,header,form,[role=navigation],[role=complementary]")) continue;
      const len = textLen(p);
      if (len >= 25 && linkDensity(p) < 0.5) n += len;
    }
    return n;
  };
  const classAndId = (el) => (typeof el.className === "string" ? el.className : "") + " " + (el.id || "");

  // Score containers by the paragraphs inside them (a small take on the Readability idea).
  function findArticle(doc) {
    const scores = new Map();
    const add = (el, n) => { if (el && el.nodeType === 1) scores.set(el, (scores.get(el) || 0) + n); };
    for (const p of doc.querySelectorAll("p, pre, blockquote")) {
      if (p.closest("nav,aside,footer,header,form,[role=navigation],[role=complementary]")) continue;
      const len = textLen(p);
      if (len < 25) continue;
      let s = 1 + Math.min(len / 100, 3) + ((p.textContent.match(/[,.;]/g) || []).length) * 0.1;
      add(p.parentElement, s);
      add(p.parentElement && p.parentElement.parentElement, s / 2);
    }
    let best = null, bestScore = 0;
    for (const [el, raw] of scores) {
      let s = raw * (1 - linkDensity(el));
      const ci = classAndId(el);
      if (NEGATIVE.test(ci)) s *= 0.3;
      if (POSITIVE.test(ci)) s *= 1.25;
      if (el.tagName === "ARTICLE" || el.getAttribute("itemprop") === "articleBody") s *= 1.5;
      if (s > bestScore) { best = el; bestScore = s; }
    }
    const article = doc.querySelector("article");
    if (article && best && article.contains(best) && textLen(article) < textLen(best) * 1.6) best = article;
    // Articles split into sibling blocks (e.g. one <section> per heading on wikis): move up
    // to the shared parent while its other children hold a good share of article text.
    for (let i = 0; best && i < 4; i++) {
      const parent = best.parentElement;
      if (!parent || parent === doc.body || parent === doc.documentElement) break;
      const own = proseLen(best);
      let more = 0;
      for (const sib of parent.children) {
        if (sib === best || NEGATIVE.test(classAndId(sib)) || sib.matches(DROP)) continue;
        if (linkDensity(sib) < 0.35) more += proseLen(sib);
      }
      if (more < own * 0.25) break;
      best = parent;
    }
    return best;
  }

  function clean(root) {
    const out = root.cloneNode(true);
    for (const el of out.querySelectorAll(DROP)) el.remove();
    // The byline is shown in the header already.
    for (const el of out.querySelectorAll('.byline, .author, [rel="author"], [itemprop="author"]')) {
      if (textLen(el) < 120) el.remove();
    }
    for (const el of [...out.querySelectorAll("div,section,ul,ol,table,figure,span,p")]) {
      if (!out.contains(el)) continue;
      const ci = classAndId(el);
      const len = textLen(el);
      const media = el.querySelector("img,picture,video");
      if (NEGATIVE.test(ci) && !POSITIVE.test(ci) && len < 2000) { el.remove(); continue; }
      if (len < 200 && !media && el.tagName !== "P" && linkDensity(el) > 0.5) { el.remove(); continue; }
      // Truly empty only: a span holding just a (non-breaking) space separates words.
      if (!el.textContent && !media && !el.querySelector("br,hr")) el.remove();
    }
    // Absolute links and images; no inline styles, handlers or classes.
    for (const el of out.querySelectorAll("*")) {
      for (const a of [...el.attributes]) {
        const n = a.name.toLowerCase();
        if (n === "href" || n === "src" || n === "alt" || n === "title" || n === "colspan" || n === "rowspan") continue;
        if (n === "srcset" && el.tagName === "IMG") continue;
        el.removeAttribute(a.name);
      }
      if (el.tagName === "A" && el.getAttribute("href")) {
        try { el.setAttribute("href", new URL(el.getAttribute("href"), location.href).href); } catch (e) { el.removeAttribute("href"); }
        if (/^\s*javascript:/i.test(el.getAttribute("href") || "")) el.removeAttribute("href");
      }
      if (el.tagName === "IMG") {
        const lazy = el.getAttribute("src") || "";
        try { if (lazy) el.setAttribute("src", new URL(lazy, location.href).href); } catch (e) { el.remove(); }
        el.setAttribute("loading", "lazy");
      }
    }
    return out;
  }

  const meta = (sel) => { const m = document.querySelector(sel); return m ? (m.getAttribute("content") || m.textContent || "").trim() : ""; };
  const found = findArticle(document);
  if (!found || textLen(found) < 300) { send({ cmd: "readerState", open: false, failed: true }); return "none"; }
  // The article's content without its own outer element (its margins and padding).
  const body = document.createElement("div");
  body.append(...clean(found).childNodes);
  const h1 = body.querySelector("h1");
  // The page's heading, unless the og:title is the better one (not just heading + site name).
  const pageH1 = ((document.querySelector("h1") || {}).textContent || "").replace(/\s+/g, " ").trim();
  const og = meta('meta[property="og:title"]');
  const title = pageH1 && (!og || og.includes(pageH1)) ? pageH1 : og || pageH1 || document.title;
  if (h1 && h1.textContent.trim() === title.trim()) h1.remove();
  const byline = meta('meta[name="author"]') || (document.querySelector('[rel="author"], .byline, [itemprop="author"]') || {}).textContent || "";
  const site = meta('meta[property="og:site_name"]') || location.hostname.replace(/^www\./, "");
  const words = (body.textContent || "").trim().split(/\s+/).length;
  const minutes = Math.max(1, Math.round(words / 230));

  const host = document.createElement("ferrix-reader");
  host.style.cssText = "all:initial;position:fixed;inset:0;z-index:2147483647;display:block";
  const shadow = host.attachShadow({ mode: "closed" });
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    :host { all: initial; }
    .wrap { position: absolute; inset: 0; overflow: auto; background: var(--bg); color: var(--fg); font-family: var(--font); }
    .wrap.light { --bg: {{--reader-light-bg}}; --fg: {{--reader-light-fg}}; --muted: {{--reader-light-muted}}; --link: {{--reader-light-link}}; --line: {{--reader-light-line}}; }
    .wrap.sepia { --bg: {{--reader-sepia-bg}}; --fg: {{--reader-sepia-fg}}; --muted: {{--reader-sepia-muted}}; --link: {{--reader-sepia-link}}; --line: {{--reader-sepia-line}}; }
    .wrap.dark { --bg: {{--reader-dark-bg}}; --fg: {{--reader-dark-fg}}; --muted: {{--reader-dark-muted}}; --link: {{--reader-dark-link}}; --line: {{--reader-dark-line}}; }
    .wrap { --bar: color-mix(in srgb, var(--bg) 92%, transparent); }
    .wrap.serif { --font: Georgia, "Iowan Old Style", "Palatino Linotype", serif; }
    .wrap.sans { --font: {{--font}}; }
    .bar { position: sticky; top: 0; display: flex; gap: 6px; align-items: center; justify-content: flex-end; padding: 8px 16px;
      background: var(--bar); backdrop-filter: blur(8px); border-bottom: 1px solid var(--line); font: {{--fs-sm}} {{--font}}; z-index: 1; }
    .bar .label { margin-right: auto; color: var(--muted); }
    button { font: inherit; color: var(--fg); background: transparent; border: 1px solid var(--line); border-radius: {{--r-pill}}; min-width: 32px; height: {{--h-ctl-sm}}; padding: 0 10px; cursor: pointer; }
    button:hover { background: color-mix(in srgb, var(--fg) 8%, transparent); }
    button:focus-visible { outline: 2px solid var(--link); outline-offset: 1px; }
    button[aria-pressed="true"] { border-color: var(--link); color: var(--link); }
    .swatch { width: 30px; min-width: 30px; padding: 0; }
    .swatch.light { background: {{--reader-light-bg}}; color: {{--reader-light-fg}}; } .swatch.sepia { background: {{--reader-sepia-bg}}; color: {{--reader-sepia-fg}}; } .swatch.dark { background: {{--reader-dark-bg}}; color: {{--reader-dark-fg}}; }
    .sep { width: 1px; height: 20px; background: var(--line); margin: 0 4px; }
    article { max-width: 680px; margin: 0 auto; padding: 40px 24px 96px; font-size: var(--size); line-height: 1.65; }
    .site { color: var(--muted); font: {{--fw-semibold}} {{--fs-sm}} {{--font}}; text-transform: uppercase; letter-spacing: .04em; }
    h1.title { font-size: 1.9em; line-height: 1.2; margin: 8px 0 10px; }
    .meta { color: var(--muted); font-size: .8em; margin-bottom: 28px; padding-bottom: 20px; border-bottom: 1px solid var(--line); }
    .content h1, .content h2, .content h3, .content h4 { line-height: 1.3; margin: 1.4em 0 .5em; }
    .content p { margin: 0 0 1em; }
    .content a { color: var(--link); }
    .content img, .content video, .content picture { max-width: 100%; height: auto; border-radius: {{--r-sm}}; }
    .wrap.dark .content img { background: {{--reader-img-bg}}; }
    .content figure { margin: 1.2em 0; } .content figcaption { color: var(--muted); font-size: .8em; }
    .content blockquote { margin: 1em 0; padding-left: 1em; border-left: 3px solid var(--line); color: var(--muted); }
    .content pre { overflow: auto; padding: 12px; border-radius: {{--r-btn}}; background: color-mix(in srgb, var(--fg) 6%, transparent); font-size: .85em; }
    .content table { border-collapse: collapse; } .content td, .content th { border: 1px solid var(--line); padding: 4px 8px; }
  `);
  shadow.adoptedStyleSheets = [sheet];

  let prefs = Object.assign({ size: 19, theme: "light", font: "serif" }, PREFS || {});
  if (prefs.theme === "auto") prefs.theme = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  const wrap = document.createElement("div");
  wrap.setAttribute("role", "dialog");
  wrap.setAttribute("aria-label", "Reader view");
  const bar = document.createElement("div");
  bar.className = "bar";
  bar.innerHTML = `<span class="label">Reader view</span>
    <button data-a="smaller" title="Smaller text" aria-label="Smaller text">A−</button>
    <button data-a="larger" title="Larger text" aria-label="Larger text">A+</button>
    <span class="sep"></span>
    <button data-a="serif" title="Serif font" aria-label="Serif font" style="font-family:Georgia,serif">Aa</button>
    <button data-a="sans" title="Sans-serif font" aria-label="Sans-serif font">Aa</button>
    <span class="sep"></span>
    <button class="swatch light" data-a="light" title="Light" aria-label="Light theme">A</button>
    <button class="swatch sepia" data-a="sepia" title="Sepia" aria-label="Sepia theme">A</button>
    <button class="swatch dark" data-a="dark" title="Dark" aria-label="Dark theme">A</button>
    <span class="sep"></span>
    <button data-a="close" title="Close reader view (F9 or Esc)" aria-label="Close reader view">✕</button>`;
  const art = document.createElement("article");
  const siteEl = document.createElement("div"); siteEl.className = "site"; siteEl.textContent = site;
  const h = document.createElement("h1"); h.className = "title"; h.textContent = title.trim();
  const m = document.createElement("div"); m.className = "meta";
  m.textContent = (byline.trim() ? byline.trim().replace(/\s+/g, " ").slice(0, 120) + " · " : "") + minutes + " min read";
  body.className = "content";
  art.append(siteEl, h, m, body);
  wrap.append(bar, art);
  shadow.append(wrap);

  function apply() {
    prefs.size = Math.min(32, Math.max(14, prefs.size));
    wrap.className = "wrap " + prefs.theme + " " + prefs.font;
    wrap.style.setProperty("--size", prefs.size + "px");
    for (const b of bar.querySelectorAll("button[data-a]")) {
      const a = b.dataset.a;
      if (a === prefs.theme || a === prefs.font) b.setAttribute("aria-pressed", "true");
      else if (["light", "sepia", "dark", "serif", "sans"].includes(a)) b.setAttribute("aria-pressed", "false");
    }
  }
  apply();
  bar.addEventListener("click", (e) => {
    const b = e.target.closest("button[data-a]");
    if (!b) return;
    const a = b.dataset.a;
    if (a === "close") { send({ cmd: "shortcut", name: "toggleReader" }); return; }
    if (a === "smaller") prefs.size -= 2;
    else if (a === "larger") prefs.size += 2;
    else if (a === "serif" || a === "sans") prefs.font = a;
    else prefs.theme = a;
    apply();
    send({ cmd: "readerPrefs", size: prefs.size, theme: prefs.theme, font: prefs.font });
  });
  const onKey = (e) => {
    if (e.key === "Escape" && !e.ctrlKey && !e.altKey) { e.preventDefault(); e.stopPropagation(); send({ cmd: "shortcut", name: "toggleReader" }); }
  };
  window.addEventListener("keydown", onKey, true);
  const prevOverflow = document.documentElement.style.overflow;
  document.documentElement.style.overflow = "hidden";
  (document.body || document.documentElement).appendChild(host);
  wrap.tabIndex = -1;
  wrap.focus({ preventScroll: true });

  Object.defineProperty(window, "__ferrixReader", {
    configurable: true,
    value: {
      close() {
        host.remove();
        window.removeEventListener("keydown", onKey, true);
        document.documentElement.style.overflow = prevOverflow;
        delete window.__ferrixReader;
        send({ cmd: "readerState", open: false });
      },
      // For tests: what the reader shows.
      info() { return { title: h.textContent, meta: m.textContent, site, text: body.textContent.replace(/\s+/g, " ").trim(), theme: prefs.theme, font: prefs.font, size: prefs.size, html: body.innerHTML }; },
      press(a) { const b = bar.querySelector('button[data-a="' + a + '"]'); if (b) b.click(); },
    },
  });
  send({ cmd: "readerState", open: true });
  return "open";
})("__RB_TOKEN__", __RB_PREFS__);
