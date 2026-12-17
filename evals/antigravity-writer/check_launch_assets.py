"""Verify the assets for an offline Antigravity writer fixture."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
import stat
import sys

from check_stream import SHA256, unique_keys

MANIFEST_NAME = "launch-assets.json"
ASSET_NAMES = ("agy", "relay", "sandbox.sb", "agent.md", "settings.json")
MAX_MANIFEST_BYTES = 4096


@contextmanager
def open_regular(directory, name):
    try:
        descriptor = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
    except OSError:
        raise ValueError(f"Cannot open regular launch file: {name}") from None
    try:
        if not stat.S_ISREG(os.fstat(descriptor).st_mode):
            raise ValueError(f"Launch file must be regular: {name}")
        with os.fdopen(descriptor, "rb", closefd=False) as source:
            yield source
    finally:
        os.close(descriptor)


def check_launch_assets(root, expected_manifest_sha256):
    if not isinstance(expected_manifest_sha256, str) or not SHA256.fullmatch(expected_manifest_sha256):
        raise ValueError("Expected manifest SHA-256 must be 64 lowercase hexadecimal characters")
    try:
        directory = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    except OSError:
        raise ValueError("Cannot open the launch asset directory") from None
    try:
        with open_regular(directory, MANIFEST_NAME) as source:
            raw = source.read(MAX_MANIFEST_BYTES + 1)
        if len(raw) > MAX_MANIFEST_BYTES:
            raise ValueError("Launch manifest exceeds the offline size limit")
        if hashlib.sha256(raw).hexdigest() != expected_manifest_sha256:
            raise ValueError("Launch manifest does not match the retained SHA-256")
        try:
            expected = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_keys)
        except (ValueError, RecursionError):
            raise ValueError("Invalid launch asset manifest") from None
        if (not isinstance(expected, dict) or expected.keys() != set(ASSET_NAMES)
                or any(not isinstance(digest, str) or not SHA256.fullmatch(digest)
                       for digest in expected.values())):
            raise ValueError("Launch manifest must identify exactly the five required assets by SHA-256")

        for name in ASSET_NAMES:
            with open_regular(directory, name) as source:
                actual = hashlib.sha256()
                for chunk in iter(lambda: source.read(1024 * 1024), b""):
                    actual.update(chunk)
            if actual.hexdigest() != expected[name]:
                raise ValueError(f"Launch asset does not match the retained SHA-256: {name}")
    finally:
        os.close(directory)
    return {"status": "offline_launch_assets_verified",
            "manifest_sha256": expected_manifest_sha256, "assets": expected}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", help="Directory containing the offline fixture assets")
    parser.add_argument("--expected-manifest-sha256", required=True,
                        help="Original manifest digest from a separately retained host receipt")
    args = parser.parse_args()
    try:
        checked = check_launch_assets(args.root, args.expected_manifest_sha256)
    except ValueError as error:
        print(str(error), file=sys.stderr)
        return 1
    except OSError:
        print("Could not read a launch asset", file=sys.stderr)
        return 1
    print(json.dumps(checked, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
