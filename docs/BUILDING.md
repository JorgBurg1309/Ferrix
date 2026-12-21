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

Ferrix is GPL-3.0-or-later. Both the installer script and the Android build first run
`cargo deny check licenses` (`cargo install cargo-deny`), which fails when a Rust dependency has a
license that is not compatible with GPL-3.0; the allowed licenses are in `deny.toml`.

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
| `history-<n>.automerge` | History, one automerge document per 90-day period; periods older than about a year are deleted (`history.json.pre-sync` is the old file) |
| `bookmarks.automerge` | Bookmarks (an automerge document; `bookmarks.json.pre-sync` is the old file) |
| `devices.json`, `sync-prefs.json` | Paired devices (public keys, names, addresses) and what syncs |
| `sync-key.bin` | This PC's device key, encrypted with DPAPI |
| `sync-settings.automerge`, `sync-tabs-*.automerge` | Synced settings, open tabs of each device |
| `sync-outbox.json` | Tabs sent to a device that has not synced yet |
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
| `src/tabs.rs`, `tab_groups.rs`, `closed_tabs.rs` | Tab models |
| `src/downloads.rs`, `settings.rs`, `session.rs` | Data models |
| `src/profile.rs` | Profile folder; memory-only storage for private windows |
| `src/popups.rs`, `permissions.rs`, `site_data.rs`, `privacy_signals.rs` | Privacy features |
| `src/reader.rs`, `screenshot.rs`, `save_page.rs`, `pip.rs`, `spellcheck.rs` | Page features |
| `src/extensions.rs`, `win_register.rs`, `single_instance.rs` | Extensions, Windows integration |
| `src/internal_pages.rs`, `ipc.rs` | `ferrix://` pages; messages between the UI/pages and Rust |
| `src/automation.rs` | Driver for scripted UI test runs (`RB_SCRIPT`) |
| `crates/ferrix-core/` | Shared with Android: Bead (`blocker.rs`), history, bookmarks and their HTML import/export, JSON storage, address bar input and suggestions (`url_util.rs`, `omnibox.rs`, `tab_search.rs`) |
| `crates/ferrix-android/` | ferrix-core for Kotlin, through UniFFI |
| `android/` | The Android app (Kotlin, Jetpack Compose, Android System WebView; Servo tabs in `ServoView.kt` and `crates/ferrix-android/src/servo_android.rs`) |
| `ui/` | Browser UI (`shell.html`, menus and panels), injected scripts and Ferrix's pages |
| `crates/ferrix-core/src/crdt.rs`, `sync/` | Device sync: automerge documents, the encrypted transport (`wire`), pairing, sessions (`engine`) and the service both apps run (`hub`) |
| `src/sync_service.rs` | Device sync on Windows: DPAPI key, mDNS, the pairing QR code |
| `assets/` | Logo and icons, the bundled EasyList and EasyPrivacy filter lists, the new tab artwork |
| `installer/` | Inno Setup script |
| `tools/` | Installer build, license list, Servo build environment |

## Android

The Android app is in `android/`; it builds `crates/ferrix-core` for the phone with cargo-ndk and
calls it through UniFFI. Pages are drawn by the Android System WebView.

Requirements:

- JDK 21 (`JAVA_HOME`), the Android SDK with platform 37.2, build tools 37 and NDK 30.0.16248370
  (`android/local.properties`: `sdk.dir=C:/Android/Sdk`).
- `cargo install cargo-ndk` and `rustup target add aarch64-linux-android x86_64-linux-android`.
- Python 3 on the `PATH`: the build writes Settings > Open-source licenses (`licenses.json`) with
  `tools/gen_licenses.py --android`, from the Gradle dependencies (AboutLibraries plugin) and the Rust
  crates of the phone library (`cargo metadata`). It fails if a dependency has no license.

```sh
cd android
./gradlew assembleDebug          # Rust for arm64-v8a and x86_64, Kotlin bindings, debug APK
./gradlew installDebug           # onto a running emulator or a phone with USB debugging
./gradlew testDebugUnitTest      # Kotlin unit tests
./gradlew connectedDebugAndroidTest   # UI tests on the emulator or phone (need internet)
./gradlew assembleRelease bundleRelease   # release APK and AAB (arm64-v8a only)
```

With `-Pferrix.servo=true` the library includes Servo for "Servo engine" tabs (from the page
menu, experimental). It needs the LLVM from [`SERVO_SETUP.md`](SERVO_SETUP.md) (`-Pferrix.llvm=<folder>`,
default `~/tools/llvm`), downloads a prebuilt SpiderMonkey for Android, and makes the APK much larger.
`BrowserTest.servoShowsAPage` only runs in such a build.

Release builds are signed with the key described in `~/.ferrix/keystore.properties` (keys `storeFile`,
`storePassword`, `keyAlias`, `keyPassword`); without that file they are unsigned. Keep the keystore out
of the repo. The outputs are in `android/app/build/outputs/apk/release/` and `bundle/release/`.

`ScreenshotTest` saves every screen in light and dark on the device. Run it with
`./gradlew installDebug installDebugAndroidTest`, then
`adb shell am instrument -w -e class app.ferrix.ScreenshotTest app.ferrix.test/androidx.test.runner.AndroidJUnitRunner`,
and `adb pull /sdcard/Android/data/app.ferrix/files/screenshots`.

## Device sync

Bookmarks and history are automerge documents (CRDTs), so two devices' changes merge without a
server. `ferrix_core::sync` carries them: a cleartext header (protocol version and mode), a Noise
handshake (XX between paired devices; XXpsk3 with the QR code's one-time secret while pairing),
then encrypted, length-prefixed messages; a session exchanges automerge sync messages per shared
document. Both apps run the same `sync::hub::Hub`. Discovery: mDNS `_ferrix-sync._tcp` on TCP port
47600 (or the next free one up to 47609); a device's address can also be set by hand.

Tests: `cargo test -p ferrix-core` covers convergence (proptest: random edits on two or three
devices), the protocol (pairing, wrong or removed keys, expired codes, versions, sizes, cut
connections), two hubs end to end, and a recording relay that checks nothing readable crosses the
wire. End to end with the real apps (the emulator reaches the PC as 10.0.2.2):

```sh
RB_SYNC_LOCAL=1 RB_DATA_DIR=<temp folder> ferrix.exe      # listens on 127.0.0.1 only
# Settings > Devices > Pair a phone, copy the code text (window.syncQrText in the page), then:
adb shell "am instrument -w -e class app.ferrix.SyncE2ETest -e pair '<code text>' app.ferrix.test/androidx.test.runner.AndroidJUnitRunner"
# and confirm the code on the PC.
```

## Licenses

`THIRD-PARTY-LICENSES` lists the licenses of the crates, the WebView2 runtime and the Servo engine
(MPL-2.0) that Ferrix uses. Regenerate it with `python tools/gen_licenses.py --servo`.
