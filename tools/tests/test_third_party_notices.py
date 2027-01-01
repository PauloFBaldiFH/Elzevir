# SPDX-License-Identifier: GPL-3.0-or-later
"""The notices that go in the packages: every library, each text once, and no silent gap."""

import importlib.util
import pathlib
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "third-party-notices.py"
spec = importlib.util.spec_from_file_location("third_party_notices", SCRIPT)
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)


class Notices(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = pathlib.Path(folder.name)

    def crate(self, name, files=(), **fields):
        folder = self.root / name
        folder.mkdir()
        for file, text in dict(files).items():
            (folder / file).write_text(text)
        return {
            "id": name,
            "name": name,
            "version": "1.0.0",
            "source": "registry",
            "license": "MIT",
            "authors": [],
            "repository": f"https://example.org/{name}/{name}",
            "manifest_path": str(folder / "Cargo.toml"),
            **fields,
        }

    def test_the_same_text_is_written_once_for_everyone_who_has_it(self):
        crates = [
            self.crate("one", {"LICENSE-MIT": "Copyright A\n  Permission."}),
            self.crate("two", {"LICENSE": "Copyright A Permission.\n"}),
            self.crate("three", {"COPYING": "Copyright B", "src.rs": "code"}),
        ]
        written = tool.notices(crates, {})
        self.assertIn("\none 1.0.0, two 1.0.0\n", written)
        self.assertEqual(written.count("Copyright A"), 1)
        self.assertIn("Copyright B", written)
        self.assertNotIn("code", written)

    def test_a_crate_without_a_file_uses_the_notice_of_its_repository(self):
        place = "https://github.com/some/place"
        crates = [
            self.crate("core", {"LICENSE": "Copyright the place"}, repository=place + "/tree/x"),
            self.crate("part", repository=place + ".git"),
        ]
        self.assertIn("core 1.0.0, part 1.0.0", tool.notices(crates, {}))

    def test_a_crate_without_any_file_gets_the_text_of_its_license(self):
        crates = [
            self.crate("both", license="MIT OR Apache-2.0"),
            self.crate("named", authors=["Ana <ana@example.org>"]),
        ]
        written = tool.notices(crates, {})
        self.assertIn("Apache License", written)
        self.assertIn("Copyright (c) Ana\n", written)
        self.assertNotIn("ana@example.org", written)

    def test_a_crate_that_names_no_author_uses_those_of_its_repository(self):
        place = "https://github.com/some/place"
        crates = [
            self.crate("core", authors=["Ana <ana@example.org>"], repository=place),
            self.crate("part", repository=place + "/tree/x"),
            self.crate("window", repository="https://github.com/wravery/webview2-rs"),
        ]
        written = tool.notices(crates, {})
        self.assertIn("core 1.0.0, part 1.0.0", written)
        self.assertIn("Copyright (c) Bill Avery\n", written)

    def test_the_boost_license_asks_for_no_notice_in_a_program(self):
        written = tool.notices([self.crate("clip", license="BSL-1.0")], {})
        self.assertIn("BSL-1.0, which asks for no notice", written)

    def test_a_library_with_no_notice_stops_the_package(self):
        with self.assertRaisesRegex(SystemExit, "no notice for lost 1.0.0"):
            tool.notices([self.crate("lost")], {})

    def test_what_only_the_tests_use_is_left_out(self):
        packages = [self.crate("elzevir", source=None)]
        packages += [self.crate(name) for name in ("used", "tested", "deep")]

        def node(name, *deps):
            deps = [{"pkg": pkg, "dep_kinds": [{"kind": kind}]} for pkg, kind in deps]
            return {"id": name, "deps": deps}

        nodes = [node("elzevir", ("used", None), ("tested", "dev")), node("used", ("deep", None))]
        nodes += [node("tested"), node("deep")]
        metadata = {"packages": packages, "resolve": {"nodes": nodes}}
        found = [crate["name"] for crate in tool.carried_crates(metadata, "elzevir")]
        self.assertEqual(found, ["deep", "used"])

    def test_every_notice_that_is_not_of_a_crate_is_in_the_repository(self):
        for carried in tool.CARRIED.values():
            for path in carried.values():
                self.assertTrue((tool.ROOT / path).is_file(), path)


if __name__ == "__main__":
    unittest.main()
