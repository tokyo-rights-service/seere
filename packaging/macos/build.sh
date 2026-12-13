#!/bin/bash
# Build on macOS from the repository root. Run package.sh after preparing notices.
set -euo pipefail

if [[ $(uname -s) != Darwin ]]; then
    echo "build.sh: macOS is required" >&2
    exit 1
fi

target=aarch64-apple-darwin
export DUCKDB_LIB_DIR="$PWD/target/$target/duckdb"
export DUCKDB_STATIC=0
mkdir -p "$DUCKDB_LIB_DIR" builds
archive=$(mktemp "target/$target/.duckdb.XXXXXXXX")
trap 'rm -f "$archive"' EXIT
curl -fLsS --retry 3 -o "$archive" \
    https://github.com/duckdb/duckdb/releases/download/v2.0.1/duckdb-shared-libs-osx-arm64.tar.gz
sha256=d71e4800350f1135bc3f80a2e5cbcc01e199ca03759edf5a376db308b514b341
echo "$sha256  $archive" | shasum -a 256 -c -
tar -xzf "$archive" -C "$DUCKDB_LIB_DIR"

# Reserve room for package.sh to replace the library path in the Mach-O header.
export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="-C link-arg=-Wl,-headerpad_max_install_names"
package=$(cargo pkgid --locked -p seere)
set -- --no-default-features
if [[ ${SEERE_MAC_UPDATER:-0} == 1 ]]; then
    set -- "$@" --features updater
fi
out=$(cargo build --locked --release --target "$target" "$@" \
    --message-format=json-render-diagnostics | python3 -c '
import json, sys
for message in map(json.loads, sys.stdin):
    if message["reason"] == "build-script-executed" and message["package_id"] == sys.argv[1]:
        print(message["out_dir"])
' "$package")
[[ -n $out && -s $out/seere.png ]] || { echo "Missing build script icon" >&2; exit 1; }
cp "$out/seere.png" builds/seere.png
