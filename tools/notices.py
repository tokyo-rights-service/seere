"""Collect third-party documents from the exact locked Cargo target graph."""
import argparse
import os
from pathlib import Path
import subprocess
import re

parser = argparse.ArgumentParser()
parser.add_argument("target")
parser.add_argument("--extra", type=Path, action="append", default=[])
parser.add_argument("--output", type=Path, default=Path("builds/THIRD-PARTY-NOTICES.txt"))
parser.add_argument("--updater", action="store_true")
args = parser.parse_args()
registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/src"
tree = subprocess.check_output([
    "cargo", "tree", "--locked", "--no-default-features", "--target", args.target,
    *(["--features", "updater"] if args.updater else []),
    "--edges", "normal", "--prefix", "none", "--format", "{p}|{l}",
], text=True)

sections = {}
missing = []
index = []
seen = set()
for line in sorted(set(tree.splitlines())):
    package, _, license_id = line.removesuffix(" (*)").partition("|")
    name, version = package.split()[:2]
    if name == "seere" or (name, version) in seen:
        continue
    seen.add((name, version))
    roots = list(registry.glob(f"*/{name}-{version[1:]}"))
    if len(roots) != 1:
        raise SystemExit(f"Expected one Cargo source for {package}")
    root = roots[0]
    files = [p for p in root.iterdir() if p.is_file() and
             re.match(r"^(licen[sc]e|copying|notice|copyright|unlicense)", p.name, re.I)]
    if name == "epaint_default_fonts":
        files += list((root / "fonts").glob("*.txt"))
    index.append(f"{name} {version}  {license_id}  https://crates.io/crates/{name}/{version[1:]}")
    if not files:
        upstream = "egui" if name in {"egui-winit","emath","eframe","egui_glow","ecolor","epaint"} else name
        fallback = Path("packaging/licenses") / f"{upstream}-{version[1:]}.txt"
        apple = Path("packaging/licenses/apple-bindings.txt")
        if apple.exists() and any(line.startswith(f"{name} {version}  ") for line in apple.read_text().splitlines()):
            fallback = apple
        if fallback.exists():
            files.append(fallback)
        else:
            missing.append(name)
    for path in sorted(files):
        text = path.read_text(encoding="utf-8", errors="replace").strip()
        sections.setdefault(text, []).append(f"{name} {version} / {path.name}")

for path in args.extra:
    sections.setdefault(path.read_text(encoding="utf-8").strip(), []).append(path.name)
header = "seere — third-party notices\n\nDuckDB 2.0.1 uses the DuckDB Foundation license included with libduckdb-sys.\nThe seere artwork is excluded from the source code license.\n"
output = [header, "\n".join(index)]
for text, sources in sections.items():
    output.append("\n".join(sources) + "\n\n" + text)
args.output.parent.mkdir(parents=True, exist_ok=True)
args.output.write_text("\n\n".join(output) + "\n", encoding="utf-8")
print(f"{len(index)} packages, {len(sections)} texts")
if missing:
    print("NOTICE REVIEW REQUIRED — check upstream license files for:", ", ".join(missing))
    if os.environ.get("SEERE_PUBLIC_RELEASE") == "1":
        raise SystemExit("Review and supply missing notices before public distribution")
