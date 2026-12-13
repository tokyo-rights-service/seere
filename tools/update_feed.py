"""Prepare a signed stable channel locally. Never creates or publishes a release."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import time
from urllib.request import Request, urlopen

TARGETS = {"windows-x64": "win-x64", "windows-arm64": "win-arm64", "macos-arm64": "osx-arm64"}
REPO = "https://api.github.com/repos/tokyo-rights-service/seere/releases/tags/"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def canonical(data):
    return json.dumps(data, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode()


def artifact(path, published):
    with path.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    size = path.stat().st_size
    entry = published.get(path.name)
    require(entry and entry["state"] == "uploaded" and entry["digest"] == "sha256:" + digest
            and entry["size"] == size and 0 < size <= 1024**3, f"Missing or mismatched public asset {path.name}")
    return {"file": path.name, "sha256": digest, "size": size}


def assemble(root, release, version, notes, expires):
    require(re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version), "Invalid stable version")
    require(release["tag_name"] == "v" + version and release["draft"] is False
            and release["prerelease"] is False and release["published_at"], "Expected a public stable release")
    require(notes.strip() and len(notes.encode()) <= 4096, "Supply a short plain-text summary")
    published = {a["name"]: a for a in release["assets"]}
    assets = {}
    for target, runtime in TARGETS.items():
        folder = root / target
        suffix = "-setup.exe" if runtime.startswith("win") else ".dmg"
        installer = artifact(folder / f"seere-{version}-{target}{suffix}", published)
        installer["package"] = artifact(folder / f"seere-{version}-{runtime}-stable-full.nupkg", published)
        assets[target] = installer
    return {"schema": 1, "status": "active", "version": version, "notes": notes,
            "expires": expires, "assets": assets}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", help="e.g. 0.1.4, without the v prefix")
    parser.add_argument("--root", type=Path, default=Path("builds/velopack"))
    parser.add_argument("--notes", type=Path, required=True)
    parser.add_argument("--days", type=int, default=90)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--signature", type=Path, help="Detached Ed25519 signature of the canonical unsigned file")
    parser.add_argument("--unsigned", type=Path, help="The exact canonical file used by the offline signer")
    parser.add_argument("--public-key", help="64 hex characters, same as the build-time public key")
    args = parser.parse_args()
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", args.version), "Invalid version")
    now = int(time.time())
    require(1 <= args.days <= 180, "Use a validity between 1 and 180 days")
    expires = now + 86400 * args.days
    finalize = any([args.unsigned, args.signature, args.public_key])
    if finalize:
        require(all([args.unsigned, args.signature, args.public_key]), "Provide signature, unsigned file and public key")
        expires = json.loads(args.unsigned.read_bytes())["expires"]
        require(type(expires) is int and now < expires <= now + 180 * 86400, "Invalid expiration")
    else:
        require(args.output.resolve().is_relative_to(Path("builds").resolve()), "Stage unsigned files in builds/ only")
    request = Request(REPO + "v" + args.version, headers={"Accept": "application/vnd.github+json"})
    with urlopen(request, timeout=15) as response:
        release = json.load(response)
    active = assemble(args.root, release, args.version, args.notes.read_text(encoding="utf-8").strip(), expires)
    data = canonical(active)
    if finalize:
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
        require(args.unsigned.read_bytes() == data, "Inputs changed since signing")
        signature = args.signature.read_bytes()
        Ed25519PublicKey.from_public_bytes(bytes.fromhex(args.public_key)).verify(signature, data)
        active["signature"] = signature.hex()
        data = canonical(active) + b"\n"
    with args.output.open("xb") as f:
        f.write(data)


if __name__ == "__main__":
    main()
