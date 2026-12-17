import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import check_launch_assets as launch


class LaunchAssetTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name) / "fixture"
        self.root.mkdir()
        self.contents = {name: f"synthetic {name}\n".encode() for name in launch.ASSET_NAMES}
        self.expected = {}
        for name, content in self.contents.items():
            (self.root / name).write_bytes(content)
            self.expected[name] = hashlib.sha256(content).hexdigest()
        self.manifest = self.root / launch.MANIFEST_NAME
        self.manifest_sha256 = self.write_manifest(json.dumps(self.expected).encode())

    def write_manifest(self, raw):
        self.manifest.write_bytes(raw)
        return hashlib.sha256(raw).hexdigest()

    def test_verifies_exact_assets(self):
        self.assertEqual(launch.check_launch_assets(self.root, self.manifest_sha256), {
            "status": "offline_launch_assets_verified",
            "manifest_sha256": self.manifest_sha256,
            "assets": self.expected,
        })

    def test_refuses_changes_to_each_asset(self):
        for name, content in self.contents.items():
            with self.subTest(name=name):
                path = self.root / name
                path.write_bytes(content + b"changed\n")
                with self.assertRaisesRegex(ValueError, f"retained SHA-256: {name}"):
                    launch.check_launch_assets(self.root, self.manifest_sha256)
                path.write_bytes(content)

    def test_refuses_a_new_manifest_even_when_it_identifies_the_changed_asset(self):
        changed = b"changed policy\n"
        (self.root / "sandbox.sb").write_bytes(changed)
        updated = dict(self.expected, **{"sandbox.sb": hashlib.sha256(changed).hexdigest()})
        self.write_manifest(json.dumps(updated).encode())
        with self.assertRaisesRegex(ValueError, "manifest does not match"):
            launch.check_launch_assets(self.root, self.manifest_sha256)

    def test_refuses_incomplete_duplicate_or_invalid_manifests(self):
        missing = {name: digest for name, digest in self.expected.items() if name != "relay"}
        duplicate = json.dumps(self.expected)[:-1] + ', "relay": "' + self.expected["relay"] + '"}'
        cases = [json.dumps(missing), json.dumps(dict(self.expected, extra="a" * 64)),
                 json.dumps(dict(self.expected, relay="B" * 64)), duplicate]
        for manifest in cases:
            with self.subTest(manifest=manifest), self.assertRaisesRegex(ValueError, "[Mm]anifest"):
                digest = self.write_manifest(manifest.encode())
                launch.check_launch_assets(self.root, digest)

    def test_refuses_missing_nonregular_and_linked_assets(self):
        path = self.root / "agy"
        path.unlink()
        with self.assertRaisesRegex(ValueError, "Cannot open regular launch file: agy"):
            launch.check_launch_assets(self.root, self.manifest_sha256)
        path.mkdir()
        with self.assertRaisesRegex(ValueError, "must be regular: agy"):
            launch.check_launch_assets(self.root, self.manifest_sha256)
        path.rmdir()
        elsewhere = self.root.parent / "outside"
        elsewhere.write_bytes(self.contents["agy"])
        path.symlink_to(elsewhere)
        with self.assertRaisesRegex(ValueError, "Cannot open regular launch file: agy"):
            launch.check_launch_assets(self.root, self.manifest_sha256)

    def test_launcher_fixture_runs_only_after_a_pass(self):
        command = [sys.executable, "-B", launch.__file__, str(self.root),
                   "--expected-manifest-sha256", self.manifest_sha256]
        marker = self.root.parent / "started"
        fixture = [sys.executable, "-c", "from pathlib import Path; import sys; Path(sys.argv[1]).touch()",
                   str(marker)]
        (self.root / "settings.json").write_bytes(b"private synthetic marker\n")
        refused = subprocess.run(command, capture_output=True)
        if refused.returncode == 0:
            subprocess.run(fixture, check=True)
        self.assertEqual(refused.returncode, 1)
        self.assertEqual(refused.stdout, b"")
        self.assertNotIn(b"private synthetic marker", refused.stderr)
        self.assertFalse(marker.exists())

        (self.root / "settings.json").write_bytes(self.contents["settings.json"])
        approved = subprocess.run(command, capture_output=True, check=True)
        self.assertEqual(json.loads(approved.stdout)["status"], "offline_launch_assets_verified")
        subprocess.run(fixture, check=True)
        self.assertTrue(marker.is_file())


if __name__ == "__main__":
    unittest.main()
