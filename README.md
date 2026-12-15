# RustSurf

RustSurf is a desktop web browser for Windows, written in Rust. Pages are rendered by the
system **WebView2** runtime through [`wry`](https://crates.io/crates/wry), and
windows are created with [`tao`](https://crates.io/crates/tao). The browser UI (tab strip,
toolbar, bookmarks bar, find bar, menu) is a small HTML/CSS/JS layer in its own webview; all
logic and storage live in Rust. See `DECISIONS.md` for why.

## Features

- Address bar with back / forward / reload / stop / home, a loading spinner and progress bar.
  Text that is not a URL is searched (DuckDuckGo by default; Ecosia, Bing, Brave and
  Startpage can be chosen instead). Prefix with `?` to force a search.
- Tabs: open, close, switch, drag to reorder, drag out into a new window, titles and
  favicons, middle-click to close, reopen closed tab.
- History saved to disk, with a searchable page at `rustsurf://history`. Most-visited sites appear on the new tab page.
- Bookmarks with a star in the address bar, a bookmarks bar and a manager at `rustsurf://bookmarks`.
- Downloads with progress, pause/resume/cancel and a list at `rustsurf://downloads`.
- Find in page (Ctrl+F), zoom (Ctrl +/-/0, Ctrl+wheel), fullscreen (F11).
- Settings at `rustsurf://settings`:
  - home page
  - search engine
  - theme (system/light/dark)
  - bookmarks bar
  - download folder
  - session restore
  - clear browsing data
- Private windows (Ctrl+Shift+N) that write nothing to the profile and leave no data behind.
- Session restore, dark mode, an app menu (⋮), and a keyboard shortcut list at
  `rustsurf://shortcuts` (Ctrl+/).

## Requirements

- Windows 10 or 11 with the **WebView2 Runtime**. It ships with Windows 11
  and current Windows 10. Otherwise get it from
  the WebView2 Evergreen Runtime installer (the RustSurf installer can install it too).
- Rust 1.85+ (edition 2024) with the MSVC toolchain (`rustup default stable-msvc`).

## Build and run

```sh
cargo run                       # debug build
cargo build --release           # optimized build
target/release/rustsurf.exe # run the release build
```

Command-line options:

```sh
rustsurf.exe https://example.com other.org   # open these URLs as tabs
rustsurf.exe --private                       # start with a private window
```

The release build has no console window. The debug build logs to the console.

## Where data is stored

The profile is plain JSON in `%LOCALAPPDATA%\RustSurf`:

| File | Contents |
| --- | --- |
| `settings.json` | Settings |
| `history.json` | History |
| `bookmarks.json` | Bookmarks |
| `downloads.json` | Download list |
| `session.json` | Open tabs from the last session |

WebView2's own data (cookies, cache, local storage) is in the `webview2` subfolder. Private
windows use a temporary WebView2 folder that is deleted when the last private window closes.

Environment variables (used mainly for testing):

| Variable | Effect |
| --- | --- |
| `RB_DATA_DIR` | Use a different profile folder. |
| `RB_DOWNLOAD_DIR` | Default download folder (normally `Downloads`). |
| `RB_SCRIPT=file` | Run an automation script (see below). |

## Tests

```sh
cargo test                     # unit tests: URL parsing, history, bookmarks, downloads, storage, settings, session, IPC, tabs
cargo clippy -- -D warnings
tools/check.sh                 # fmt + build + clippy + tests in one go (Git Bash)
```

The UI is tested end-to-end with small scripts in `tests/scripts/`. They drive the real app
through `RB_SCRIPT`, and some of them need the local test server:

```sh
python tools/testserver.py &                               # localhost:8765
tools/autotest.sh tests/scripts/m6.txt m6 60               # script, profile name, timeout (s)
```

Results go to `shots/automation.log` and screenshots go to `shots/`.

## Project layout

| Path | Contents |
| --- | --- |
| `src/main.rs` | Event loop, debounced saving |
| `src/app.rs` | Windows, tabs, IPC dispatch, shortcuts, downloads, find, zoom, private mode |
| `src/window.rs` | Per-window state and layout |
| `src/tabs.rs` | Generic tab strip model |
| `src/url_util.rs` | Address-bar input → URL or search, internal `rustsurf://` URLs |
| `src/history.rs`, `bookmarks.rs`, `downloads.rs`, `settings.rs`, `session.rs` | Data models |
| `src/storage.rs`, `profile.rs` | JSON persistence (disk or memory-only for private windows) |
| `src/download_hook.rs` | WebView2 download events (progress, pause, cancel) |
| `src/internal_pages.rs` | `rustsurf://` page server |
| `src/ipc.rs` | Messages between the UI/pages and Rust |
| `src/automation.rs` | Test script driver |
| `ui/` | Browser UI (`shell.html`, `menu.html`), injected scripts and internal pages |
| `tools/` | Test helpers |
