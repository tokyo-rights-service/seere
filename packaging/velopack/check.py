"""Check the generated full package before staging a candidate with its installer."""
import hashlib
import json
from pathlib import Path
import shutil
import struct
import sys
from zipfile import ZipFile


def require(condition, message):
    if not condition:
        raise SystemExit(f"Velopack: {message}")


def stage(raw, destination, version, runtime):
    channel = f"{runtime}-stable"
    index = raw / f"releases.{channel}.json"
    assets = json.loads(index.read_text(encoding="utf-8-sig"))["Assets"]
    require(len(assets) == 1, "Expected one full update per channel")
    asset = assets[0]
    package = raw / f"seere-{version}-{channel}-full.nupkg"
    require((asset["PackageId"], asset["Version"], asset["Type"], asset["FileName"]) ==
            ("seere", version, "Full", package.name), "Unexpected update metadata")
    require(package.stat().st_size == asset["Size"] and
            hashlib.sha256(package.read_bytes()).hexdigest() == asset["SHA256"].lower(),
            "Update package differs from its channel index")
    with ZipFile(package) as archive:
        names = archive.namelist()
        for item in ["LICENSE", "THIRD-PARTY-NOTICES.txt"]:
            require(any(name.endswith("/" + item) for name in names), f"Missing {item}")
        if runtime.startswith("win-"):
            expected_machine = {"win-x64": 0x8664, "win-arm64": 0xAA64}[runtime]
            for filename in ["seere.exe", "duckdb.dll", "seere_ExecutionStub.exe", "Squirrel.exe"]:
                with archive.open("lib/app/" + filename) as stream:
                    stream.seek(60)
                    offset, = struct.unpack("<I", stream.read(4))
                    stream.seek(offset)
                    header, machine = struct.unpack("<4sH", stream.read(6))
                    require(header == b"PE\0\0" and machine == expected_machine,
                            f"Incorrect architecture for {filename}")
        else:
            for item in ["MacOS/seere", "MacOS/UpdateMac", "Frameworks/libduckdb.dylib"]:
                require(any(name.endswith("/Contents/" + item) for name in names),
                        f"Missing {item}")
    shutil.copy2(package, destination)
    shutil.copy2(index, destination)
    for path in list(destination.iterdir()):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        path.with_name(path.name + ".sha256").write_text(f"{digest}  {path.name}\n")


if __name__ == "__main__":
    stage(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], sys.argv[4])
