# Building Ferrix

Ferrix is a desktop web browser for Windows, written in Rust. Pages are rendered by the system
**WebView2** runtime through [`wry`](https://crates.io/crates/wry), and windows are created with
[`tao`](https://crates.io/crates/tao). The browser UI (tab strip, toolbar, menus, Ferrix's own
pages) is a small HTML/CSS/JS layer in `ui/`; all logic and storage live in Rust. Design tokens
(colors, sizes, motion) live in `ui/theme.css`.

Optionally, pages can also be drawn by [Servo](https://servo.org/) 0.6, the web engine written in
Rust (cargo feature `servo-engine`). Ferrix's own pages are drawn by Servo in builds that include
it; private windows always use WebView2.

## Requirements

- Windows 10 (1809) or 11, x64, with the WebView2 Runtime (part of Windows 11 and current
  Windows 10).
- Rust 1.85+ (edition 2024) with the MSVC toolchain: `rustup default stable-msvc`.
- Only for the Servo engine: Rust 1.88+, the Visual Studio 2022 C++ build tools and LLVM/clang
  19+. Step by step in [`SERVO_SETUP.md`](SERVO_SETUP.md).

## Build and run

```sh
cargo run                       # debug build
cargo build --release           # optimized build
target/release/ferrix.exe       # run the release build
```

With the Servo engine (Git Bash; one-time setup in `SERVO_SETUP.md`):

```sh
. tools/servo_env.sh                                       # LLVM for Servo's C/C++ parts
cargo build --release --features servo-engine              # release build with both engines
cargo build --profile dev-servo --features servo-engine    # faster dev build (dependencies optimized)
```

The first Servo build downloads a prebuilt SpiderMonkey and takes several minutes. Without the
feature, Ferrix uses WebView2 only and the Servo menu items and settings are hidden.

The release build has no console window; the debug build logs to the console.

### Command-line options

```sh
ferrix.exe https://example.com other.org   # open these as tabs (in the running Ferrix if there is one)
ferrix.exe --private                       # start with a private window
ferrix.exe --register | --unregister       # add / remove the browser registration for this user
```

## Installer

Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`)
and run `tools/build_installer.sh` in Git Bash. It builds the release exe with both engines and
writes `dist/Ferrix-Setup-<version>.exe`. It needs the Servo setup;
`FERRIX_NO_SERVO=1 tools/build_installer.sh` builds a WebView2-only installer without it.

The installer (`installer/ferrix.iss`) installs for the current user by default, adds Start menu
entries for Ferrix and a private window, registers Ferrix as a browser Windows can make the
default, and checks for the WebView2 Runtime.

## Tests

```sh
cargo test                                   # unit tests
cargo clippy --all-targets -- -W clippy::pedantic
```

With Servo, run the same with `--profile dev-servo --features servo-engine` after
`. tools/servo_env.sh`.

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
closes. `RB_DATA_DIR` points Ferrix at a different profile folder and `RB_DOWNLOAD_DIR` sets the
default download folder.

## Project layout

| Path | Contents |
| --- | --- |
| `src/main.rs` | Startup, single instance, event loop |
| `src/app.rs` | Windows, tabs, IPC dispatch, shortcuts, downloads, menus, private mode |
| `src/window.rs`, `frame.rs`, `float.rs` | Per-window state and layout; custom title bar and Mica; popup windows |
| `src/wv2.rs` | Direct WebView2 calls that wry does not expose |
| `src/engine.rs`, `servo_engine.rs`, `win_keys.rs` | The `Engine` trait per tab (WebView2 and Servo), Servo tabs and their keyboard input |
| `src/tabs.rs`, `tab_groups.rs`, `tab_search.rs`, `closed_tabs.rs` | Tab models |
| `src/url_util.rs`, `omnibox.rs` | Address bar input to URL or search, suggestions, `ferrix://` URLs |
| `src/history.rs`, `bookmarks.rs`, `downloads.rs`, `settings.rs`, `session.rs` | Data models |
| `src/storage.rs`, `profile.rs` | JSON persistence (background writer; memory-only for private windows) |
| `src/blocker.rs`, `popups.rs`, `permissions.rs`, `site_data.rs`, `privacy_signals.rs` | Privacy features |
| `src/reader.rs`, `screenshot.rs`, `save_page.rs`, `pip.rs`, `spellcheck.rs` | Page features |
| `src/extensions.rs`, `bookmark_html.rs`, `win_register.rs`, `single_instance.rs` | Extensions, import/export, Windows integration |
| `src/internal_pages.rs`, `ipc.rs` | `ferrix://` pages; messages between the UI/pages and Rust |
| `src/automation.rs` | Driver for scripted UI test runs (`RB_SCRIPT`) |
| `ui/` | Browser UI (`shell.html`, menus and panels), injected scripts and Ferrix's pages |
| `assets/` | Logo and icons, the bundled EasyList and EasyPrivacy filter lists, the new tab artwork |
| `installer/` | Inno Setup script |
| `tools/` | Installer build, license list, Servo build environment |

## Licenses

`THIRD-PARTY-LICENSES` lists the licenses of the crates, the WebView2 runtime and the Servo engine
(MPL-2.0) that Ferrix uses. Regenerate it with `python tools/gen_licenses.py --servo`.
