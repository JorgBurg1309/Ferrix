# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate THIRD-PARTY-LICENSES from `cargo license --json` and the license files
shipped inside each crate in the local cargo registry.

Usage: python tools/gen_licenses.py [--servo]   (run from the repo root; needs cargo-license)
  --servo  include the crates of the `servo-engine` feature (release builds ship Servo, phase 3)

       python tools/gen_licenses.py --android <aboutlibraries.json> <out.json>
  The Android app's licenses.json (run by its Gradle build): the Gradle dependencies (as exported
  by the AboutLibraries plugin), the Rust crates of the phone library with Servo, and the bundled
  filter lists. Exits non-zero if any of them has no license.
"""

import hashlib
import json
import os
import subprocess
import sys
from collections import OrderedDict

OWN_CRATES = ("ferrix", "ferrix-core", "ferrix-android")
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

The WebView2 loader from Microsoft's WebView2 SDK (WebView2LoaderStatic.lib,
shipped in the webview2-com-sys crate) is linked into the Ferrix binary. It is
licensed as follows:

Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors 
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
"""

FILTER_LISTS_NOTICE = """\
================================================================================
Ad and tracker filter lists (EasyList, EasyPrivacy)
================================================================================
Ferrix bundles the EasyList and EasyPrivacy filter lists (assets/filters/) for its
built-in ad and tracker blocker. They are written by The EasyList authors
(https://easylist.to/) and are used under the GNU General Public License,
version 3 or (at your option) any later version, the license of Ferrix itself
and one of the two licenses the lists are offered under (the other is Creative
Commons Attribution-ShareAlike 3.0 Unported). The lists are included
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


def android_crates():
    """Every normal dependency of ferrix-android built for the phone with Servo (cargo license
    leaves out the Servo crates there: they are behind a target-specific optional dependency)."""
    meta = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--filter-platform", "aarch64-linux-android",
        "--features", "ferrix-android/servo",
    ]))
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    start = next(i for i, p in pkgs.items() if p["name"] == "ferrix-android")
    seen, todo = set(), [start]
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]):
                todo.append(d["pkg"])
    return [{k: pkgs[i].get(k) for k in ("name", "version", "license", "repository")} for i in seen]


# Components in the APK that neither Gradle nor Cargo lists.
ANDROID_EXTRAS = [
    {"name": "EasyList and EasyPrivacy", "version": "bundled", "website": "https://easylist.to/",
     "license": "GPL-3.0-or-later", "text": FILTER_LISTS_NOTICE},
    {"name": "libc++ (Android NDK)", "version": "NDK", "website": "https://libcxx.llvm.org/",
     "license": "Apache-2.0 WITH LLVM-exception", "spdx": "Apache-2.0",
     "text": "libc++, the C++ standard library of the Android NDK, is part of the LLVM Project and is "
             "licensed under the Apache License v2.0 with LLVM Exceptions "
             "(https://llvm.org/LICENSE.txt). The Apache License 2.0 text follows.\n\n"},
]


def android_json(aboutlibraries, out):
    """licenses.json for the Android app: {"libraries": [...], "licenses": {id: {name, text}}}."""
    about = json.load(open(aboutlibraries, encoding="utf-8"))
    licenses = {k: {"name": v.get("name") or k, "text": v.get("content") or ""} for k, v in about["licenses"].items()}
    libs = []
    for l in about["libraries"]:
        libs.append({
            "name": l.get("name") or l["uniqueId"], "version": l.get("artifactVersion") or "",
            "kind": "Android", "website": l.get("website") or "",
            "license": ", ".join(licenses[i]["name"] for i in l.get("licenses", []) if i in licenses),
            "ids": [i for i in l.get("licenses", []) if licenses.get(i, {}).get("text")],
        })
    # Rust crates: the license files they ship, else the standard text of their SPDX license.
    by_spdx = {}
    for c in sorted(android_crates(), key=lambda c: (c["name"], c["version"])):
        if c["name"] in OWN_CRATES:
            continue
        d = crate_dir(c["name"], c["version"])
        ids = []
        for t in [read_text(p) for p in (license_files(d) if d else [])]:
            h = "rust-" + hashlib.sha1(t.encode()).hexdigest()[:10]
            licenses.setdefault(h, {"name": c["license"] or "", "text": t})
            ids.append(h)
        libs.append({"name": c["name"], "version": c["version"], "kind": "Rust",
                     "website": c.get("repository") or "", "license": c["license"] or "", "ids": ids})
    markers = {"MPL-2.0": "Mozilla Public License Version 2.0", "Apache-2.0": "Apache License",
               "MIT": "Permission is hereby granted, free of charge", "BSD-3-Clause": "Neither the name",
               "Unicode-3.0": "UNICODE LICENSE V3", "Zlib": "This software is provided 'as-is'"}
    for k, v in licenses.items():
        for spdx, marker in markers.items():
            if marker in v["text"] and (spdx != "MIT" or "Apache License" not in v["text"]):
                by_spdx.setdefault(spdx, k)
    for lib in libs:
        if not lib["ids"]:
            spdx = lib["license"].replace("(", " ").replace(")", " ").replace("/", " ").split()
            lib["ids"] = [by_spdx[x] for x in spdx if x in by_spdx][:1]
    for e in ANDROID_EXTRAS:
        key = "extra-" + hashlib.sha1(e["name"].encode()).hexdigest()[:10]
        text = e["text"] + (licenses[by_spdx[e["spdx"]]]["text"] if "spdx" in e else "")
        licenses[key] = {"name": e["license"], "text": text}
        libs.append({"name": e["name"], "version": e["version"], "kind": "Bundled", "website": e["website"],
                     "license": e["license"], "ids": [key]})
    # The build check: every component names a license and carries its text.
    bad = [f"{l['name']} {l['version']}" for l in libs if not l["license"] or not l["ids"]]
    if bad:
        print("No license information for:\n  " + "\n  ".join(bad), file=sys.stderr)
        return 1
    used = {i for l in libs for i in l["ids"]}
    libs.sort(key=lambda l: l["name"].lower())
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "w", encoding="utf-8", newline="\n") as fh:
        # Ferrix's own license comes first on the licenses screen.
        own = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "LICENSE"), encoding="utf-8").read()
        json.dump({"ferrix": {"license": "GPL-3.0-or-later", "text": own}, "libraries": libs, "licenses": {k: v for k, v in licenses.items() if k in used}}, fh,
                  ensure_ascii=False, separators=(",", ":"))
    print(f"{len(libs)} components, {len(used)} license texts")
    return 0


def main():
    if sys.argv[1:2] == ["--android"]:
        return android_json(sys.argv[2], sys.argv[3])
    servo = "--servo" in sys.argv[1:]
    cmd = ["cargo", "license", "--json", "--avoid-build-deps", "--avoid-dev-deps",
           "--filter-platform", "x86_64-pc-windows-msvc"]
    if servo:
        cmd += ["--features", "servo-engine"]
    crates = [c for c in json.loads(subprocess.check_output(cmd)) if c["name"] not in OWN_CRATES]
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
        "Ferrix itself is free software under the GNU General Public License, version 3",
        "or (at your option) any later version (GPL-3.0-or-later); see the file LICENSE.",
        "The components below keep their own licenses.",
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
