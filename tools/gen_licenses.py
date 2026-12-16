"""Generate THIRD-PARTY-LICENSES from `cargo license --json` and the license files
shipped inside each crate in the local cargo registry.

Usage: python tools/gen_licenses.py [--servo]   (run from the repo root; needs cargo-license)
  --servo  include the crates of the `servo-engine` feature (release builds ship Servo, phase 3)
"""

import hashlib
import json
import os
import subprocess
import sys
from collections import OrderedDict

OWN_CRATE = "ferrix"
LICENSE_PREFIXES = ("license", "licence", "copying", "unlicense", "notice")

WEBVIEW2_NOTICE = """\
================================================================================
WebView2 Runtime
================================================================================
Ferrix renders web pages with the Microsoft Edge WebView2 Runtime (Evergreen),
which is installed system-wide on Windows 10/11 and is NOT redistributed inside
the Ferrix binary. When the Ferrix installer bootstraps the runtime, it is
downloaded from Microsoft and installed under Microsoft's own license terms.

The WebView2 Runtime is (c) Microsoft Corporation and is licensed under the
Microsoft Software License Terms for the Microsoft Edge WebView2 Runtime. A copy
of those terms is installed with the runtime and is available from Microsoft at
https://developer.microsoft.com/microsoft-edge/webview2/ . Ferrix is not
affiliated with or endorsed by Microsoft.

The `webview2-com` / `webview2-com-sys` crates listed below provide the Rust
bindings to the WebView2 API (MIT licensed).
"""

FILTER_LISTS_NOTICE = """\
================================================================================
Ad and tracker filter lists (EasyList, EasyPrivacy)
================================================================================
Ferrix bundles the EasyList and EasyPrivacy filter lists (assets/filters/) for its
built-in ad and tracker blocker. They are written by The EasyList authors
(https://easylist.to/) and are used under the Creative Commons
Attribution-ShareAlike 3.0 Unported license
(https://creativecommons.org/licenses/by-sa/3.0/), one of the two licenses the
lists are offered under (the other is GPL-3.0-or-later). The lists are included
unmodified; their headers name the version bundled.
"""

SERVO_NOTICE = """\
================================================================================
Servo web engine (experimental second engine)
================================================================================
Ferrix can show pages with Servo (https://servo.org/), version 0.6.0, which is
compiled into the Ferrix binary. Servo is (c) The Servo Project Developers and
is licensed under the Mozilla Public License 2.0 (MPL-2.0); its crates are
listed below with their licenses. Ferrix uses Servo unmodified. The source code
of Servo 0.6.0 is available at https://github.com/servo/servo (tag v0.6.0) and
from crates.io (https://crates.io/crates/servo/0.6.0); the MPL-2.0 text is
included below.

Servo includes native code that is compiled into the Ferrix binary as well:
- SpiderMonkey, Mozilla's JavaScript engine (MPL-2.0), via the mozjs_sys crate,
  with parts of ICU (Unicode License V3) and double-conversion (BSD-3-Clause).
  Source: https://github.com/servo/mozjs
- ANGLE, the OpenGL ES implementation on Direct3D (BSD-3-Clause), via the
  mozangle crate. Source: https://github.com/servo/mozangle
- HarfBuzz text shaping (MIT "Old MIT" license), via the harfbuzz-sys crate.
The license texts shipped with these crates are included below.
"""


MIT_TEXT = """\
MIT License

Copyright (c) the {name} authors (see {repo})

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""


def registry_dirs():
    home = os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo")
    src = os.path.join(home, "registry", "src")
    return [os.path.join(src, d) for d in os.listdir(src)] if os.path.isdir(src) else []


def crate_dir(name, version):
    for reg in registry_dirs():
        d = os.path.join(reg, f"{name}-{version}")
        if os.path.isdir(d):
            return d
    return None


def license_files(d):
    out = []
    for f in sorted(os.listdir(d)):
        p = os.path.join(d, f)
        if os.path.isfile(p) and f.lower().startswith(LICENSE_PREFIXES):
            out.append(p)
    return out


def read_text(p):
    with open(p, encoding="utf-8", errors="replace") as fh:
        return fh.read().replace("\r\n", "\n").strip() + "\n"


def main():
    servo = "--servo" in sys.argv[1:]
    cmd = [
        "cargo", "license", "--json", "--avoid-build-deps", "--avoid-dev-deps",
        "--filter-platform", "x86_64-pc-windows-msvc",
    ]
    if servo:
        cmd += ["--features", "servo-engine"]
    raw = subprocess.check_output(cmd)
    crates = [c for c in json.loads(raw) if c["name"] != OWN_CRATE]
    crates.sort(key=lambda c: (c["name"], c["version"]))

    texts = OrderedDict()  # hash -> (text, [crate ids])
    rows = []
    missing = []
    for c in crates:
        cid = f"{c['name']} {c['version']}"
        d = crate_dir(c["name"], c["version"])
        files = license_files(d) if d else []
        bodies = [read_text(p) for p in files]
        if not bodies and (c["license"] or "") == "MIT":
            # crate publishes no license file: use the standard MIT text
            bodies = [MIT_TEXT.format(name=c["name"], repo=c.get("repository") or "crates.io")]
        if not bodies:
            missing.append(cid)
        refs = []
        for t in bodies:
            h = hashlib.sha1(t.encode()).hexdigest()[:10]
            texts.setdefault(h, (t, []))[1].append(cid)
            refs.append(h)
        rows.append((cid, c["license"] or "see license text", c.get("repository") or "", refs))

    # Crates without their own license file: point to a standard text of each license they use
    # (another crate ships it), so every crate in the list has a license text reference.
    markers = {
        "MPL-2.0": "Mozilla Public License Version 2.0",
        "Apache-2.0": "Apache License",
        "MIT": "Permission is hereby granted, free of charge",
        "BSD-3-Clause": "Neither the name",
        "BSL-1.0": "Boost Software License - Version 1.0",
        "Unicode-3.0": "UNICODE LICENSE V3",
    }
    canonical = {}
    for h, (t, _) in texts.items():
        for spdx, marker in markers.items():
            if marker in t and (spdx != "MIT" or "Apache License" not in t):
                canonical.setdefault(spdx, h)
    for i, (cid, lic, repo, refs) in enumerate(rows):
        if refs:
            continue
        ids = [x for x in lic.replace("(", " ").replace(")", " ").split() if x not in ("OR", "AND", "WITH")]
        found = [canonical[x] for x in ids if x in canonical]
        if found:
            rows[i] = (cid, lic, repo, found)
            texts[found[0]][1].append(cid + " (standard text)")
            if cid in missing:
                missing.remove(cid)

    lines = [
        "THIRD-PARTY SOFTWARE NOTICES AND LICENSES",
        "",
        "Ferrix is built from the open-source Rust crates listed below. Each crate is",
        "used under the license shown (where a choice is offered, Ferrix uses it under",
        "any of the listed options). Full license texts follow the list; identical texts",
        "are printed once and reference the crates that ship them.",
        "",
        "Generated by tools/gen_licenses.py from `cargo license`.",
        "",
        WEBVIEW2_NOTICE,
        *([SERVO_NOTICE] if servo else []),
        FILTER_LISTS_NOTICE,
        "=" * 80,
        f"Rust crates ({len(rows)})",
        "=" * 80,
    ]
    w = max(len(r[0]) for r in rows)
    for cid, lic, repo, refs in rows:
        lines.append(f"{cid.ljust(w)}  {lic}")
        if repo:
            lines.append(f"{''.ljust(w)}  {repo}")
        if refs:
            lines.append(f"{''.ljust(w)}  license text: {', '.join('[' + r + ']' for r in refs)}")
    if missing:
        lines += ["", "Crates without a bundled license file (standard text of the SPDX license applies):"]
        lines += [f"  {m}" for m in missing]
    lines.append("")
    for h, (t, users) in texts.items():
        lines += ["=" * 80, f"[{h}] used by: {', '.join(users)}", "=" * 80, t]
    with open("THIRD-PARTY-LICENSES", "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(lines))
    print(f"{len(rows)} crates, {len(texts)} distinct license texts, {len(missing)} without file")
    return 0


if __name__ == "__main__":
    sys.exit(main())
