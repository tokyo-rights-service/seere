#!/usr/bin/env bash
# Run at the repository root on a build host with NSIS 3 and the Rust target installed.
set -euo pipefail
case "${1:-}" in
  arm64) target=aarch64-pc-windows-gnullvm ;;
  x64) target=x86_64-pc-windows-gnullvm ;;
  *) echo "Usage: $0 arm64|x64" >&2; exit 2 ;;
esac
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
out="$PWD/builds"
dest="${CARGO_TARGET_DIR:-target}/$target/release"
mkdir -p "$out"
stage=$(mktemp -d "$out/.windows.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
: "${DUCKDB_LIB_DIR:?Set to the corresponding DuckDB 2.0.1 Windows library directory}"
cargo build --release --locked --no-default-features --target "$target"
cp "$dest/seere.exe" "$DUCKDB_LIB_DIR/duckdb.dll" LICENSE "$stage/"
python3 tools/notices.py "$target" --output "$stage/THIRD-PARTY-NOTICES.txt" "${@:2}"
makensis -V2 "-DARCH=$1" "-DVERSION=$version" "-DPAYLOAD=$stage" \
    "-DOUTPUT=$out/seere-$version-windows-$1-setup.exe" packaging/windows/seere.nsi
sha256sum "$out/seere-$version-windows-$1-setup.exe"
