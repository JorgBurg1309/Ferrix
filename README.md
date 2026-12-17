<img src="assets/logo/ferrix.svg" width="72" height="72" alt="Ferrix logo">

# Ferrix

Ferrix is a desktop web browser for Windows, written in Rust. Pages are rendered by the
system **WebView2** runtime through [`wry`](https://crates.io/crates/wry), and
windows are created with [`tao`](https://crates.io/crates/tao). The browser UI (tab strip,
toolbar, bookmarks bar, find bar, menus) is a small HTML/CSS/JS layer in its own webview; all
logic and storage live in Rust. See `DECISIONS.md` for why and `DESIGN.md` for the look (all design tokens live in `ui/theme.css`; `DESIGN_AUDIT.md` is the phase 4 audit).

**Two engines.** Besides WebView2, Ferrix can draw pages with [Servo](https://servo.org/) 0.6 (the
web engine written in Rust), as an experimental option: right-click a tab and choose *Reopen in
Servo*, or pick the engine for new tabs in Settings → Engine. A teal **Servo** label in the address
bar shows which tabs use it; `ferrix://engines` lists what works where, and `ENGINE_COMPAT.md` how
30 popular sites look in both engines. Ferrix's own pages (new tab, settings, history, ...) are drawn
by Servo; Settings → Engines → *Render Ferrix pages with Servo* turns that off, and private windows
always use WebView2.

![Ferrix with three tabs and the app menu](screenshots/menu-light.png)

| | |
| --- | --- |
| ![New tab page, dark](screenshots/newtab-dark.png) | ![Reader view](screenshots/reader-light.png) |
| ![Tabs on the side](screenshots/vertical-tabs-dark.png) | ![Downloads panel](screenshots/downloads-panel-light.png) |
| ![Settings](screenshots/settings-light.png) | ![Keyboard shortcuts](screenshots/shortcuts-dark.png) |

## Features

**Browsing**
- Address bar with back / forward / reload / stop / home, a loading spinner and progress bar.
  Text that is not a web address is searched (DuckDuckGo by default; Google, Ecosia, Bing, Brave
  and Startpage can be chosen). Start with `?` to force a search.
- Suggestions while you type: matching history and bookmarks, plus search suggestions from the
  chosen engine (can be turned off).
- Security indicator: padlock for HTTPS, "Not secure" for HTTP, a warning page for certificate
  errors, and site information (permissions, cookies, connection) behind the icon.
- HTTPS-only mode: upgrades to HTTPS and warns before opening a site with no secure version.
- New tab page with a search box and your most-visited sites.
- Find in page (Ctrl+F), zoom (Ctrl +/-/0, Ctrl+wheel), full screen (F11).
- Reader view (F9) with font size, serif/sans and light/sepia/dark choices.
- Built-in PDF viewer, print (Ctrl+P), save page as (Ctrl+S).
- Screenshots of the visible part (Ctrl+Shift+S) or the full page, saved to Downloads.
- Picture in picture for videos (right-click a video, or Menu > More tools).
- Right-click menus for pages, links, images, selected text, video and audio.
- Developer tools (F12) and view source (Ctrl+U).

**Tabs and windows**
- Open, close, switch, drag to reorder, drag out into a new window or onto another window. While
  dragging, the other tabs slide aside to open a gap where the tab will land; dropping on a group
  adds the tab to it, Esc puts it back.
- Pinned tabs, mute/unmute with a sound indicator, duplicate, close others / to the right.
- Tab groups with a name and color, collapsible.
- Tab search (Ctrl+Shift+A), hover cards with the full title and a preview.
- Reopen closed tabs (Ctrl+Shift+T) and a "recently closed" list.
- Tabs on top or on the side, session restore, private windows (Ctrl+Shift+N) that write
  nothing to disk.
- Starting Ferrix again (or clicking a link in another app) opens the link in the running window.
- Memory saver: tabs you haven't looked at for a while go to sleep and wake up when you return
  (Settings → Performance; tabs playing sound or with unsent form input stay awake).

**Privacy and security**
- Ad and tracker blocker (EasyList + EasyPrivacy), off per site from the address bar.
- Pop-up blocker with "always allow for this site".
- Site permissions (camera, microphone, location, notifications, clipboard), asked per site and
  listed in settings.
- Cookies and site data per site, "clear on exit", clear browsing data (Ctrl+Shift+Delete).
- Do Not Track and Global Privacy Control.
- Saved passwords and form autofill.

**Library**
- History (`ferrix://history`, Ctrl+H), searchable.
- Bookmarks: the star in the address bar (Ctrl+D), a bookmarks bar, a manager at
  `ferrix://bookmarks`, and import/export of bookmark HTML files from other browsers.
- Downloads with a progress ring in the toolbar, a panel with pause / resume / cancel / open /
  show in folder, and the full list at `ferrix://downloads` (Ctrl+J).

**Desktop**
- Light and dark themes (follows Windows or set by hand); asks sites for their dark style too.
- Mica backdrop and a custom title bar on Windows 11, with snap layouts.
- Can be set as the default browser (Settings → Default browser); the installer registers it.
- Unpacked browser extensions at `ferrix://extensions`.
- Spell check in text fields (uses the Windows spell checker; can be turned off).
- Keyboard access to the whole UI and names for screen readers (see below); theme colors meet
  WCAG AA contrast.

## Keyboard shortcuts

The full list is at `ferrix://shortcuts` (Ctrl+/).

| Tabs and windows | |
| --- | --- |
| New tab / window / private window | Ctrl+T / Ctrl+N / Ctrl+Shift+N |
| Close tab / window | Ctrl+W, Ctrl+F4 / Ctrl+Shift+W |
| Reopen closed tab | Ctrl+Shift+T |
| Next / previous tab | Ctrl+Tab, Ctrl+PgDn / Ctrl+Shift+Tab, Ctrl+PgUp |
| Go to tab 1-8 / last tab | Ctrl+1 … Ctrl+8 / Ctrl+9 |
| Search tabs | Ctrl+Shift+A |

| Navigation | |
| --- | --- |
| Focus address bar | Ctrl+L, Alt+D |
| Move between address bar, tabs, bookmarks bar and page | F6 / Shift+F6 |
| Back / forward | Alt+Left / Alt+Right, mouse buttons 4 / 5 |
| Reload / reload ignoring cache | Ctrl+R, F5 / Ctrl+Shift+R, Ctrl+F5 |
| Stop loading | Esc |
| Home page | Alt+Home |
| Open address in a new tab | Alt+Enter in the address bar |

| Page | |
| --- | --- |
| Find / next / previous | Ctrl+F / Enter, F3, Ctrl+G / Shift+Enter, Shift+F3, Ctrl+Shift+G |
| Zoom in / out / reset | Ctrl++ / Ctrl+- / Ctrl+0 |
| Full screen / reader view | F11 / F9 |
| Print / save page as | Ctrl+P / Ctrl+S |
| Screenshot (visible part) | Ctrl+Shift+S |
| View source / developer tools | Ctrl+U / F12, Ctrl+Shift+I |

| Browser | |
| --- | --- |
| Bookmark this page / bookmarks bar / bookmark manager | Ctrl+D / Ctrl+Shift+B / Ctrl+Shift+O |
| History / downloads | Ctrl+H / Ctrl+J |
| Settings / clear browsing data | Ctrl+, / Ctrl+Shift+Delete |
| Menu | Alt+F |

With the keyboard in the tab strip: Left/Right (Up/Down for side tabs) move between tabs,
Home/End jump to the first/last, Enter selects, Delete closes, Shift+F10 opens the tab menu.
In menus: Up/Down, Enter, Esc; Right opens a sub-page ("Appearance", "More tools"), Left goes back.

## Install

Download `Ferrix-Setup-<version>.exe` and run it. It installs for the current user only (no
administrator rights), adds "Ferrix" and "Ferrix private window" to the Start menu, registers
Ferrix as a browser Windows can make the default, and can be removed from Settings → Apps.
Uninstalling asks before deleting your browsing data.

To build the installer yourself, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run
`tools/build_installer.sh` (Git Bash); it builds the release exe with both engines and writes
`dist/Ferrix-Setup-<version>.exe` (about 33 MB; the exe is about 116 MB). It needs the Servo setup from `docs/SERVO_SETUP.md`;
`FERRIX_NO_SERVO=1 tools/build_installer.sh` builds a WebView2-only installer (about 5 MB) without it.

## Requirements

- Windows 10 or 11 with the **WebView2 Runtime**. It ships with Windows 11
  and current Windows 10. Otherwise get it from
  the WebView2 Evergreen Runtime installer (the Ferrix installer checks for it).
- Rust 1.85+ (edition 2024) with the MSVC toolchain (`rustup default stable-msvc`) to build.
- Only for the Servo engine (`--features servo-engine`): Rust 1.88+, Visual Studio 2022 C++ build
  tools and LLVM/clang 19+; step by step in [`docs/SERVO_SETUP.md`](docs/SERVO_SETUP.md).

## Build and run

```sh
cargo run                       # debug build
cargo build --release           # optimized build
target/release/ferrix.exe       # run the release build
```

With the Servo engine (Git Bash; see `docs/SERVO_SETUP.md` for the one-time setup):

```sh
. tools/servo_env.sh                                       # LLVM for Servo's C/C++ parts
cargo build --release --features servo-engine              # release build with both engines
cargo build --profile dev-servo --features servo-engine    # faster dev build (dependencies optimized)
```

The first Servo build downloads a prebuilt SpiderMonkey and takes several minutes. Without the
feature, Ferrix is WebView2 only and the Servo menu items and settings are hidden.

Command-line options:

```sh
ferrix.exe https://example.com other.org   # open these as tabs (in the running Ferrix if there is one)
ferrix.exe --private                       # start with a private window
ferrix.exe --register | --unregister       # add / remove the browser registration for this user
```

The release build has no console window. The debug build logs to the console.

## Where data is stored

The profile is plain JSON in `%LOCALAPPDATA%\Ferrix`:

| File | Contents |
| --- | --- |
| `settings.json` | Settings |
| `history.json` | History |
| `bookmarks.json` | Bookmarks |
| `downloads.json` | Download list |
| `session.json` | Open tabs from the last session |
| `permissions.json` | Per-site permissions and exceptions |
| `filters.cache` | The compiled ad-block lists (rebuilt when missing or outdated) |

WebView2's own data (cookies, cache, local storage, saved passwords) is in the `webview2`
subfolder. Private windows use a temporary folder that is deleted when the last private window
closes.

Environment variables (mainly for testing):

| Variable | Effect |
| --- | --- |
| `RB_DATA_DIR` | Use a different profile folder. |
| `RB_DOWNLOAD_DIR` | Default download folder (normally `Downloads`). |
| `RB_NO_MICA=1` | Solid backdrop instead of Mica (used for screenshots). |
| `RB_SCRIPT=file` | Run an automation script (see below). |

## Tests

```sh
cargo test                     # unit tests (URL parsing, storage, models, IPC, blocker, contrast, …)
cargo clippy -- -D warnings
tools/check.sh                 # fmt + build + clippy + tests in one go (Git Bash)
```

The UI is tested end-to-end with small scripts in `tests/scripts/`. They drive the real app
through `RB_SCRIPT`, and most of them need the local test server:

```sh
python tools/testserver.py &                               # localhost:8765
tools/autotest.sh tests/scripts/h39.txt h39 60             # script, profile name, timeout (s)
```

Results go to `shots/automation.log` and screenshots go to `shots/`. `tests/scripts/tabdrag.txt`
moves the real mouse (it needs the desktop to itself: `tools/desktop_free.ps1` checks that nobody
is using it), and `python tools/bench.py --browsers ferrix --tabs 1,10 --idle-cpu` measures startup,
memory and idle CPU (results and the v1.0.0 optimization pass in `OPTIMIZE.md`; `--newtab` measures
startup with the new tab page, BENCHMARK.md). `tests/scripts/s28.txt` checks Ferrix's pages in Servo and
`tests/scripts/servo_internal_shots.txt` screenshots each of them in both engines
(`screenshots/servo-internal/`); both need a Servo build. The screenshots above are
made by `tests/scripts/p0shots.txt` (run with `RB_NO_MICA=1`; Windows draws the caption buttons
itself, so they show as a blank area in these captures).

## Project layout

| Path | Contents |
| --- | --- |
| `src/main.rs` | Startup, single instance, event loop |
| `src/app.rs` | Windows, tabs, IPC dispatch, shortcuts, downloads, menus, private mode |
| `src/window.rs`, `frame.rs` | Per-window state and layout; custom title bar and Mica |
| `src/wv2.rs` | Direct WebView2 calls that wry does not expose |
| `src/engine.rs`, `servo_engine.rs`, `win_keys.rs` | The `Engine` trait per tab (WebView2 and Servo), Servo tabs and their keyboard input |
| `src/tabs.rs`, `tab_groups.rs`, `tab_search.rs`, `closed_tabs.rs` | Tab models |
| `src/url_util.rs`, `omnibox.rs` | Address-bar input → URL or search, suggestions, `ferrix://` URLs |
| `src/history.rs`, `bookmarks.rs`, `downloads.rs`, `settings.rs`, `session.rs` | Data models |
| `src/storage.rs`, `profile.rs` | JSON persistence (background writer; memory-only for private windows) |
| `src/blocker.rs`, `popups.rs`, `permissions.rs`, `site_data.rs`, `privacy_signals.rs` | Privacy features |
| `src/reader.rs`, `screenshot.rs`, `save_page.rs`, `pip.rs`, `spellcheck.rs` | Page features |
| `src/extensions.rs`, `bookmark_html.rs`, `win_register.rs`, `single_instance.rs` | Extensions, import/export, Windows integration |
| `src/internal_pages.rs`, `ipc.rs` | `ferrix://` pages; messages between the UI/pages and Rust |
| `src/automation.rs` | Test script driver |
| `ui/` | Browser UI (`shell.html`, menus and panels), injected scripts and internal pages |
| `installer/` | Inno Setup script |
| `tools/` | Build and test helpers |

## License

See `THIRD-PARTY-LICENSES` for the licenses of the crates, the WebView2 runtime and the Servo
engine (MPL-2.0) that Ferrix uses. Regenerate it with `python tools/gen_licenses.py --servo`.
