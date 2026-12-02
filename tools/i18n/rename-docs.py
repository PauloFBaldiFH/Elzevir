#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Apply the reviewed documentation path map from the pre-rename checkout."""

from collections import defaultdict
from pathlib import Path, PurePosixPath
import posixpath
import re
import subprocess

ROOT = Path(__file__).resolve().parents[2]
MAP = ROOT / "tools/i18n/rename-map.tsv"
MARKDOWN_LINK = re.compile(r"(\]\(\s*<?|^\s{0,3}\[[^\]]+\]:\s*<?|\b(?:src|href)=\")([^\s<>#)?\"]+)", re.M)
CODE_PATH = re.compile(r"(?<=`)[a-zA-Z0-9_./-]+\.[a-zA-Z0-9]+(?=`)")


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args])


def local_path(value, old_file, new_file, moves):
    if value.startswith("/") or ":" in value:
        return value
    old_path = posixpath.normpath(posixpath.join(posixpath.dirname(old_file), value))
    if old_path not in moves:
        return value
    new_path = moves[old_path]
    new_value = posixpath.relpath(new_path, posixpath.dirname(new_file) or ".")
    if value.startswith("./") and not new_value.startswith("../"):
        new_value = "./" + new_value
    return new_value + ("/" if value.endswith("/") and not new_value.endswith("/") else "")


def transform(text, path, new_path, moves, root_pattern, basenames):
    if path.endswith(".md"):
        text = MARKDOWN_LINK.sub(
            lambda match: match[1] + local_path(match[2], path, new_path, moves), text
        )

        def code_path(match):
            value = match[0]
            if value.startswith("docs/"):
                return value
            updated = local_path(value, path, new_path, moves)
            if "/" not in value and value in basenames:
                return basenames[value]
            return updated

        text = CODE_PATH.sub(code_path, text)
    if path == "docs/" + "evidencias/importacao-v4/verificar.py":
        old_profile = '"perfis.tsv"'
        new_profile = PurePosixPath(moves[posixpath.join(posixpath.dirname(path), old_profile.strip('"'))]).name
        text = text.replace(old_profile, f'"{new_profile}"')
    return root_pattern.sub(lambda match: moves[match[0]], text)


def main():
    tracked = git("ls-files", "-z").decode().split("\0")[:-1]
    all_paths = dict(line.split("\t") for line in MAP.read_text().splitlines())
    assert set(path for path in tracked if path.startswith("docs/")) <= all_paths.keys()
    assert len(set(all_paths.values())) == len(all_paths), "duplicate destinations"
    moves = {old: new for old, new in all_paths.items() if old != new}
    names = defaultdict(set)
    for old, new in moves.items():
        names[posixpath.basename(old)].add(posixpath.basename(new))
    basenames = {old: next(iter(new)) for old, new in names.items() if len(new) == 1}
    paths = sorted(moves, key=len, reverse=True)
    root_pattern = re.compile(r"(?<![\w-])(?:" + "|".join(map(re.escape, paths)) + r")(?![\w-]|\.[\w-])")

    moving = [path for path in tracked if path in moves]
    for old in moving:
        source, destination = ROOT / old, ROOT / moves[old]
        if not source.is_file() or destination.exists():
            raise SystemExit(f"Cannot move {old} to {moves[old]}")

    updates = []
    for path in tracked:
        source = ROOT / path
        if not source.is_file() or source.suffix not in {
            ".md", ".rs", ".toml", ".yml", ".yaml", ".json", ".py", ".sh",
            ".js", ".css", ".svg", ".typ", ".pl", ".html", ".ftl", ".sql",
        }:
            continue
        protected = (
            "/tests/data/" in path
            or "/locales/pt-BR/" in path
            or path.startswith(("reference/", "samples-import-tool/", "tools/panel/", "vendor/"))
            or (path.startswith("crates/elzevir-store/src/") and source.suffix == ".sql")
        )
        if protected:
            continue
        new_path = moves.get(path, path)
        original = source.read_bytes()
        try:
            text = original.decode()
        except UnicodeDecodeError:
            continue
        updated = transform(text, path, new_path, moves, root_pattern, basenames).encode()
        if updated != original:
            updates.append((ROOT / new_path, updated))

    for old in moving:
        new = moves[old]
        (ROOT / new).parent.mkdir(parents=True, exist_ok=True)
        git("mv", "--", old, new)
    for destination, content in updates:
        destination.write_bytes(content)
    print(f"Moved {len(moving)} files and updated references in {len(updates)} files")


if __name__ == "__main__":
    main()
