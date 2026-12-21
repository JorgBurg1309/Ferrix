/* SPDX-License-Identifier: GPL-3.0-or-later */
// Injected into every webview (browser UI and pages). Forwards browser
// keyboard shortcuts to Rust over IPC. The token lives only in this closure,
// so page scripts cannot forge messages that Rust will accept.
(function (TOKEN) {
  if (window.__rbShortcutsInstalled) return;
  Object.defineProperty(window, "__rbShortcutsInstalled", { value: true });
  const ipc = window.ipc;
  if (!ipc || !ipc.postMessage) return;
  const post = ipc.postMessage.bind(ipc);
  const stringify = JSON.stringify;
  const send = (msg) => { msg.token = TOKEN; post(stringify(msg)); };

  const CODE_KEYS = {
    Equal: "=", Minus: "-", NumpadAdd: "+", NumpadSubtract: "-", Numpad0: "0",
    BracketLeft: "[", BracketRight: "]",
  };

  function keyName(e) {
    if (e.code && e.code.startsWith("Key")) return e.code.slice(3);
    if (e.code && e.code.startsWith("Digit")) return e.code.slice(5);
    if (e.code && CODE_KEYS[e.code]) return CODE_KEYS[e.code];
    return e.key;
  }

  function combo(e) {
    let s = "";
    if (e.ctrlKey) s += "Ctrl+";
    if (e.altKey) s += "Alt+";
    if (e.shiftKey) s += "Shift+";
    return s + keyName(e);
  }

  // combo -> command
  const MAP = {
    "Ctrl+T": "newTab", "Ctrl+Shift+T": "reopenTab", "Ctrl+Shift+A": "searchTabs", "Ctrl+W": "closeTab", "Ctrl+F4": "closeTab",
    "Ctrl+Tab": "nextTab", "Ctrl+PageDown": "nextTab", "Ctrl+Shift+Tab": "prevTab", "Ctrl+PageUp": "prevTab",
    "Ctrl+L": "focusAddress", "Alt+D": "focusAddress", "F6": "paneNext", "Shift+F6": "panePrev",
    "Ctrl+R": "reload", "F5": "reload", "Ctrl+Shift+R": "hardReload", "Ctrl+F5": "hardReload", "Shift+F5": "hardReload",
    "Alt+ArrowLeft": "back", "Alt+ArrowRight": "forward", "BrowserBack": "back", "BrowserForward": "forward",
    "Alt+Home": "home",
    "Ctrl+F": "find", "F3": "findNext", "Ctrl+G": "findNext", "Shift+F3": "findPrev", "Ctrl+Shift+G": "findPrev",
    "Ctrl+=": "zoomIn", "Ctrl+Shift+=": "zoomIn", "Ctrl++": "zoomIn", "Ctrl+Shift++": "zoomIn",
    "Ctrl+-": "zoomOut", "Ctrl+Shift+-": "zoomOut", "Ctrl+0": "zoomReset",
    "F11": "fullscreen", "F9": "toggleReader",
    "Ctrl+H": "history", "Ctrl+J": "downloads", "Ctrl+D": "bookmark", "Ctrl+Shift+B": "toggleBookmarksBar",
    "Ctrl+Shift+O": "bookmarks", "Ctrl+N": "newWindow", "Ctrl+Shift+N": "newPrivateWindow",
    "F12": "devtools", "Ctrl+Shift+I": "devtools", "Ctrl+P": "print", "Ctrl+S": "savePage", "Ctrl+Shift+S": "screenshotVisible", "Ctrl+U": "viewSource", "Ctrl+Shift+Delete": "clearData",
    "Ctrl+,": "settings", "Ctrl+/": "shortcuts", "Ctrl+Shift+W": "closeWindow",
    "Alt+F": "menu",
  };
  for (let i = 1; i <= 9; i++) MAP["Ctrl+" + i] = "tab" + i;

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      // Not consumed: pages may use Escape. Rust closes the find bar / exits fullscreen if open.
      send({ cmd: "shortcut", name: "escape" });
      return;
    }
    const c = combo(e);
    const name = MAP[c];
    if (!name) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    send({ cmd: "shortcut", name });
  }, true);

  // Mouse back/forward buttons.
  window.addEventListener("mouseup", (e) => {
    if (e.button === 3) { e.preventDefault(); send({ cmd: "shortcut", name: "back" }); }
    if (e.button === 4) { e.preventDefault(); send({ cmd: "shortcut", name: "forward" }); }
  }, true);

  // Page-specific additions (content.js for web pages) are spliced in here,
  // so they can use `send` without exposing it to page scripts.
  /*@@EXTRA@@*/
})("__RB_TOKEN__");
