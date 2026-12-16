# Building Ferrix with the Servo engine (Windows)

The default build (`cargo build`) uses only WebView2 and needs nothing below. The Servo engine is the
Cargo feature `servo-engine` (`cargo build --features servo-engine`). This page lists every step that
was needed on the development PC (Windows 11 26300, x64) so the build can be repeated.

Servo version: `servo = "=0.6.0"` (the current LTS, see DECISIONS.md "Phase 3: Servo version").

## 1. Rust

- Rust 1.88 or newer (Servo 0.6 MSRV), MSVC host toolchain: `rustup default stable-x86_64-pc-windows-msvc`.
  Used: rustc 1.100.1.

## 2. Visual Studio 2022 build tools

From the Visual Studio Installer ("Modify"), workload *Desktop development with C++* plus:
- MSVC v143 - VS 2022 C++ x64/x86 build tools (Latest) - used 14.44.35207
- C++ ATL for latest v143 build tools (x86 & x64)
- Windows 11 SDK (10.0.19041 or newer) - used 10.0.26100.0

Used: Visual Studio Community 2022 17.14. Servo recommends having only one Visual Studio installed.

## 3. LLVM / clang (19 or newer)

Servo's C/C++ dependencies and `bindgen` need clang and a 64-bit `libclang.dll`.

The LLVM MSI (`winget install LLVM.LLVM`) needs an administrator prompt. In an unattended session that
prompt cannot be answered, so the portable release archive was used instead (no admin rights, nothing
registered system-wide):

```sh
mkdir -p "$USERPROFILE/tools/llvm-dl" "$USERPROFILE/tools/llvm"
curl -L -o "$USERPROFILE/tools/llvm-dl/llvm.tar.xz" \
  "https://github.com/llvm/llvm-project/releases/download/llvmorg-23.1.7/clang%2Bllvm-23.1.7-x86_64-pc-windows-msvc.tar.xz"
tar -xJf "$USERPROFILE/tools/llvm-dl/llvm.tar.xz" -C "$USERPROFILE/tools/llvm" --strip-components=1
"$USERPROFILE/tools/llvm/bin/clang.exe" --version   # clang version 23.1.7
```

(The `llvm-dl` folder with the 860 MB archive can be deleted afterwards.) Then, in every shell that
builds Ferrix with Servo:

```sh
. tools/servo_env.sh     # sets LIBCLANG_PATH and puts LLVM's bin first on PATH
```

With the LLVM installer instead, set `LIBCLANG_PATH=C:\Program Files\LLVM\bin` (or `FERRIX_LLVM` for
the helper).

## 4. SpiderMonkey (JavaScript engine)

Nothing to install. With Servo's default features (`js_jit`, `intl`) the `mozjs_sys` build script
downloads a prebuilt SpiderMonkey archive from https://github.com/servo/mozjs/releases, so the first
build needs network access. MozillaBuild is only needed when building SpiderMonkey from source
(`MOZJS_FROM_SOURCE=1`); offline builds can point `MOZJS_ARCHIVE` at a downloaded archive.

## 5. Graphics: ANGLE

Servo draws with OpenGL ES through `surfman`. Its Windows default (WGL, native OpenGL) failed on this PC:

```
panicked at glow-0.17.0\src\native.rs:69:13:
Reading GL_VERSION failed. Make sure there is a valid GL context currently active.
```

Ferrix therefore enables surfman's ANGLE backend (OpenGL ES on Direct3D 11, built from source and
linked statically, no extra DLLs): `surfman = { features = ["sm-angle-builtin", "sm-angle-default"] }`,
plus `surfman::declare_surfman!()` at the crate root (selects the discrete GPU on hybrid laptops).

## 6. Build

```sh
. tools/servo_env.sh
cargo build --features servo-engine            # debug
cargo build --release --features servo-engine  # release (installer)
cargo build --profile dev-servo --features servo-engine   # development: Ferrix unoptimized, deps at -O2
```

A plain debug build of Servo is very slow at run time (pages take seconds to lay out); the
`dev-servo` profile (Cargo.toml) keeps Ferrix's own code fast to rebuild and optimizes the
dependencies, giving `target/dev-servo/ferrix.exe`.

Times on a Ryzen 7 9800X3D: a clean release build of the Servo library took about 4.5 minutes; the
ANGLE backend adds about 3 minutes once; the release build of Ferrix with Servo took 5.8 minutes. Servo makes
the release `ferrix.exe` about 115 MB larger (10.2 MB without Servo, 125.7 MB with it).

## 7. Check that it works

A stand-alone probe (Servo's `winit_minimal` example + ANGLE + a pixel readback) was used before the
integration: it loaded Wikipedia and saved a correct rendering. Inside Ferrix, open a tab in Servo
(tab context menu) or set the default engine in Settings, see ferrix://engines. Automated checks:
`tests/scripts/s2.txt`, `s27.txt` and `s3.txt` (run with `RB_EXE=target/dev-servo/ferrix.exe
sh tools/autotest.sh <script> <new-profile-name> 150` and `python tools/testserver.py 8765`), and
the site comparison `python tools/compat.py run servo` (ENGINE_COMPAT.md).

## Troubleshooting (from the Servo book)

- `libclang` errors: `LIBCLANG_PATH` must point at a 64-bit `libclang.dll`; check `rustup show` uses
  the `x86_64-pc-windows-msvc` host.
- `api-ms-win-crt-runtime-l1-1-0.dll` missing: set `WindowsSdkDir=C:\Program Files (x86)\Windows Kits\10`.
- Linker error `__std_search_1`: update all Visual Studio components to the latest version.
