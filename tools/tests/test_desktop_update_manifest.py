# SPDX-License-Identifier: GPL-3.0-or-later
"""The desktop update manifest covers every system or none."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools" / "desktop-update-manifest.py"
ENDINGS = ["_x64-setup.exe", "_amd64.AppImage", "_amd64.deb", "_aarch64.app.tar.gz"]


def run(tag, folder):
    return subprocess.run([sys.executable, "-I", str(SCRIPT), tag, str(folder)], capture_output=True, text=True)


def release(folder, version, signed):
    for ending in ENDINGS:
        name = f"Elzevir_{version}{ending}"
        (folder / name).write_bytes(b"package")
        if ending in signed:
            (folder / f"{name}.sig").write_text(f"signature of {name}\n", encoding="utf-8")


class DesktopUpdateManifestTests(unittest.TestCase):
    def test_every_signed_system_is_listed_with_its_release_url(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            release(folder, "1.2.3-alpha.4", ENDINGS)
            result = run("v1.2.3-alpha.4", folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((folder / "desktop-update.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["version"], "1.2.3-alpha.4")
            self.assertTrue(manifest["pub_date"].endswith("Z"))
            self.assertEqual(
                sorted(manifest["platforms"]),
                ["darwin-aarch64", "linux-x86_64", "linux-x86_64-deb", "windows-x86_64"],
            )
            self.assertTrue(manifest["platforms"]["linux-x86_64-deb"]["url"].endswith("_amd64.deb"))
            windows = manifest["platforms"]["windows-x86_64"]
            self.assertEqual(windows["signature"], "signature of Elzevir_1.2.3-alpha.4_x64-setup.exe")
            self.assertEqual(
                windows["url"],
                "https://github.com/PauloFBaldiFH/Elzevir/releases/download/v1.2.3-alpha.4/Elzevir_1.2.3-alpha.4_x64-setup.exe",
            )

    def test_a_release_without_signatures_has_no_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            release(folder, "1.2.3", [])
            result = run("v1.2.3", folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertFalse((folder / "desktop-update.json").exists())

    def test_a_partial_set_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            release(folder, "1.2.3", ENDINGS[:3])
            result = run("v1.2.3", folder)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("darwin-aarch64", result.stderr)
            self.assertFalse((folder / "desktop-update.json").exists())

    def test_a_signature_without_its_file_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            release(folder, "1.2.3", ENDINGS)
            (folder / "Elzevir_1.2.3_amd64.AppImage").unlink()
            self.assertNotEqual(run("v1.2.3", folder).returncode, 0)

    def test_invalid_tags_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            for tag in ["1.2.3", "v1.2", "v1.2.3/../x"]:
                self.assertEqual(run(tag, Path(tmp)).returncode, 2, tag)


if __name__ == "__main__":
    unittest.main()
