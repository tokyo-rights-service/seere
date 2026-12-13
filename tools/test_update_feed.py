"""Offline fixture only. All key material is temporary and stays in memory."""
import hashlib
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from update_feed import TARGETS, assemble, canonical


def main(root):
    version = "0.1.10"
    release = {"tag_name": "v" + version, "draft": False, "prerelease": False,
               "published_at": "2026-12-13", "assets": []}
    for target, runtime in TARGETS.items():
        (root / target).mkdir()
        suffix = "-setup.exe" if runtime.startswith("win") else ".dmg"
        for name in (f"seere-{version}-{target}{suffix}", f"seere-{version}-{runtime}-stable-full.nupkg"):
            content = name.encode()
            (root / target / name).write_bytes(content)
            release["assets"].append(dict(name=name, state="uploaded", size=len(content),
                                          digest="sha256:" + hashlib.sha256(content).hexdigest()))

    def build(data):
        return assemble(root, data, version, "改善と修正\n日本語・한글・\\", int(time.time()) + 120)

    key = Ed25519PrivateKey.generate()
    data = build(release)
    data["signature"] = key.sign(canonical(data)).hex()
    path = root / "feed.json"
    path.write_bytes(canonical(data))
    subprocess.run(["cargo", "test", "--locked", "--no-default-features", "--features", "updater",
                    "updates::tests::generated_feed", "--", "--ignored", "--exact"], check=True,
                   env=dict(os.environ, TEST_UPDATE_FEED=str(path), TEST_UPDATE_KEY=key.public_key().public_bytes_raw().hex()))
    for diff in [{"draft": True}, {"prerelease": True}, {"tag_name": "v0.1.11"}, {"assets": release["assets"][:-1]},
                 {"assets": [dict(a, digest="wrong") for a in release["assets"]]}]:
        try:
            build({**release, **diff})
        except ValueError:
            continue
        raise AssertionError(f"Accepted invalid release {diff}")


if __name__ == "__main__":
    with TemporaryDirectory() as tmp:
        main(Path(tmp))
