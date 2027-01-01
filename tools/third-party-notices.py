#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the notices of everything the program carries inside it.

The licenses of the libraries ask that their notice goes along with the program. A package has
three files and the installers of every version accept no other, so the notices follow the
license of Elzevir in `LICENSE`:

    python3 tools/third-party-notices.py --target x86_64-unknown-linux-musl >> package/LICENSE

It fails when a library has no notice to give, so a package is never published without one.
"""

import argparse
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
NOTICE = re.compile(r"(licen[sc]e|copying|copyright|notice|unlicense)", re.IGNORECASE)
RULE = "=" * 80

# What is in each program and is no crate of the registry: where its notice is.
CARRIED = {
    "elzevir": {
        "Liberation fonts": "crates/elzevir-print/fonts/OFL.txt",
        "Blockly": "crates/elzevir-web/assets/blockly/LICENSE",
        "x25519-dalek": "vendor/x25519-dalek/LICENSE",
    },
    "elzevir-desktop": {
        "xterm.js": "desktop/ui/vendor/xterm/LICENSE",
        "xterm.js, addon-fit": "desktop/ui/vendor/xterm/LICENSE-addon-fit",
        "Tauri, window interface": "desktop/ui/vendor/tauri/LICENSE-MIT",
    },
}

# The updaters of every version refuse a LICENSE over 4 MiB.
MOST = 3 * 1024 * 1024

# Who holds the copyright of crates that were published without a notice and name no author:
# the publisher that crates.io shows, by repository.
HOLDERS = {"https://github.com/wravery/webview2-rs": ["Bill Avery"]}

APACHE = "crates/elzevir-web/assets/blockly/LICENSE"

MIT = """Copyright (c) {holders}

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
SOFTWARE."""


def carried_crates(metadata, package):
    """The crates from elsewhere that `package` is built with: not those that only its tests
    or its build scripts use, which no one receives."""
    packages = {one["id"]: one for one in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    waiting = [one["id"] for one in metadata["packages"] if one["name"] == package]
    if not waiting:
        raise SystemExit(f"error: there is no package {package}")
    seen = set()
    while waiting:
        one = waiting.pop()
        if one in seen:
            continue
        seen.add(one)
        for dependency in nodes[one]["deps"]:
            if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                waiting.append(dependency["pkg"])
    crates = (packages[one] for one in seen)
    return sorted(
        (one for one in crates if one["source"]), key=lambda one: (one["name"], one["version"])
    )


def text_of(path):
    text = path.read_bytes().decode("utf-8", errors="replace")
    return text.replace("\r\n", "\n").strip("\n")


def own_texts(crate):
    """The notices in the folder of a crate."""
    folder = pathlib.Path(crate["manifest_path"]).parent
    found = []
    for path in sorted(folder.iterdir()):
        if NOTICE.match(path.name) and path.suffix not in (".rs", ".toml"):
            found += sorted(path.iterdir()) if path.is_dir() else [path]
    if crate.get("license_file"):
        named = folder / crate["license_file"]
        if named.is_file() and named not in found:
            found.append(named)
    return [text for text in (text_of(path) for path in found if path.is_file()) if text]


def home(crate):
    """The repository of a crate, without the folder inside it."""
    address = (crate.get("repository") or "").removesuffix("/").removesuffix(".git")
    return "/".join(address.split("/")[:5]).lower()


def holders_of(crate):
    """The people a crate names as its authors, without their addresses."""
    return [re.sub(r"\s*<[^>]*>", "", author) for author in crate.get("authors") or []]


def lent_text(crate, siblings, holders):
    """The notice of a crate that was published without one: that of a crate of the same
    repository, or the text of a license it names. `holders` has the authors of each
    repository, for a crate that names none."""
    if home(crate) and siblings.get(home(crate)):
        return siblings[home(crate)]
    names = re.split(r"[^A-Za-z0-9.\-]+", crate.get("license") or "")
    if "Apache-2.0" in names:
        return [text_of(ROOT / APACHE)]
    people = holders_of(crate) or holders.get(home(crate)) or HOLDERS.get(home(crate))
    if "MIT" in names and people:
        return [MIT.format(holders=", ".join(people))]
    # "unless such copies [...] are solely in the form of machine-executable object code".
    if "BSL-1.0" in names:
        return [f"Under the license {crate['license']}, which asks for no notice in a program."]
    # The license asks for no notice.
    if "0BSD" in names or "CC0-1.0" in names:
        return [f"Under the license {crate['license']}, which asks for no notice."]
    return []


def notices(crates, carried, program="elzevir"):
    """Each text once, after the names of everything it is the notice of."""
    own = {id(crate): own_texts(crate) for crate in crates}
    siblings = {}
    holders = {}
    for crate in crates:
        if home(crate) and holders_of(crate):
            holders.setdefault(home(crate), holders_of(crate))
        if own[id(crate)]:
            siblings.setdefault(home(crate), own[id(crate)])
    texts = {}
    without = []

    def add(name, text):
        key = " ".join(text.split())
        texts.setdefault(key, (text, []))[1].append(name)

    for name, path in carried.items():
        add(name, text_of(ROOT / path))
    for crate in crates:
        name = f"{crate['name']} {crate['version']}"
        found = own[id(crate)] or lent_text(crate, siblings, holders)
        if not found:
            without.append(f"{name} ({crate.get('license')})")
        for text in found:
            add(name, text)
    if without:
        raise SystemExit("error: no notice for " + ", ".join(without))
    parts = [
        f"\n{RULE}\nNotices of the libraries and fonts inside {program}\n{RULE}\n\n"
        "Elzevir is distributed under the license above. What it is built with keeps its own\n"
        "license, and each notice follows the names of what it is the notice of.\n"
    ]
    for text, names in texts.values():
        parts.append(f"\n{RULE}\n{', '.join(names)}\n{RULE}\n\n{text}\n")
    written = "".join(parts)
    if len(written.encode()) > MOST:
        raise SystemExit("error: the notices are larger than what the updaters accept")
    return written


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", required=True)
    parser.add_argument("--manifest-path", default=str(ROOT / "Cargo.toml"))
    parser.add_argument("--package", choices=CARRIED, default="elzevir")
    parser.add_argument("--append-to", type=pathlib.Path, help="a file, instead of the output")
    given = parser.parse_args()
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    command += ["--filter-platform", given.target, "--manifest-path", given.manifest_path]
    metadata = json.loads(subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout)
    crates = carried_crates(metadata, given.package)
    written = notices(crates, CARRIED[given.package], given.package).encode()
    if given.append_to:
        with given.append_to.open("ab") as file:
            file.write(written)
    else:
        sys.stdout.buffer.write(written)
    print(f"notices of {len(crates)} libraries", file=sys.stderr)


if __name__ == "__main__":
    main()
