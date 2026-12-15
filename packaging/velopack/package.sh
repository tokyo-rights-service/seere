#!/usr/bin/env bash
# Standalone, opt-in updater packages. This script never publishes a release.
set -euo pipefail

fail() { echo "Velopack: $*" >&2; exit 1; }
platform=${1:-}
case "$platform" in
  windows-x64) target=x86_64-pc-windows-gnullvm; runtime=win-x64 ;;
  windows-arm64) target=aarch64-pc-windows-gnullvm; runtime=win-arm64 ;;
  macos-arm64)
    [[ $(uname -s) == Darwin && $(uname -m) == arm64 ]] || fail "Use an Apple silicon Mac"
    target=aarch64-apple-darwin
    runtime=osx-arm64
    ;;
  *) fail "Expected windows-x64, windows-arm64 or macos-arm64 followed by optional --extra PATH pairs" ;;
esac
shift
# Only pass extra attribution files through to notices.py.
check_extras() {
    while [[ $# -gt 0 ]]; do
        [[ $1 == --extra && $# -ge 2 && -f ${2:-} ]] || fail "Expected --extra PATH"
        shift 2
    done
}
check_extras "$@"
[[ ${SEERE_UPDATE_PUBLIC_KEY:-} =~ ^[a-fA-F0-9]{64}$ ]] || fail "Set SEERE_UPDATE_PUBLIC_KEY (64 hexadecimal digits)"
[[ $(vpk --help) == *"Velopack CLI 1.3.39-g8d2844f (prerelease),"* ]] || fail "Install vpk 1.3.39-g8d2844f"
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Expected a stable version"
channel=$runtime-stable
root=${SEERE_PACKAGE_DIR:-builds/velopack}
out=$root/$platform
[[ ! -e $out ]] || fail "$out already exists. Select a new SEERE_PACKAGE_DIR."
mkdir -p "$root"
stage=$(mktemp -d "$root/.${platform}.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
release=$stage/raw
bundle=$stage/verified
mkdir "$bundle"
common=(pack --legacyConsole --skip-updates --packId seere --packTitle seere --packVersion "$version"
        --channel "$channel" --runtime "$runtime" --outputDir "$release" --delta None)
if [[ $platform == windows-* ]]; then
    : "${DUCKDB_LIB_DIR:?Set DUCKDB_LIB_DIR to the target DuckDB DLL directory}"
    src=${CARGO_TARGET_DIR:-target}/$target/release
    payload=$stage/payload
    mkdir "$payload"
    package=$(cargo pkgid --locked -p seere)
    icon=$(cargo build --release --locked --no-default-features --features updater \
        --target "$target" --message-format=json-render-diagnostics | python3 -c '
import json, sys
for m in map(json.loads, sys.stdin):
    if m["reason"] == "build-script-executed" and m["package_id"] == sys.argv[1]:
        print(m["out_dir"] + "/seere.ico")
' "$package")
    [[ -s $icon ]] || fail "Missing application icon"
    cp "$src/seere.exe" "$DUCKDB_LIB_DIR/duckdb.dll" LICENSE "$payload/"
    python3 tools/notices.py "$target" --updater --output "$payload/THIRD-PARTY-NOTICES.txt" "$@"
    if [[ -n ${SEERE_WINDOWS_SIGN_TEMPLATE:-} ]]; then
        common+=(--signTemplate "$SEERE_WINDOWS_SIGN_TEMPLATE")
    else
        [[ ${SEERE_PUBLIC_RELEASE:-0} != 1 ]] || fail "Provide SEERE_WINDOWS_SIGN_TEMPLATE for signed packages"
        echo "Unsigned Windows test build. Do not distribute."
    fi
    vpk '[win]' "${common[@]}" --packDir "$payload" --mainExe seere.exe --icon "$icon" \
        --shortcuts StartMenuRoot --noPortable
    cp "$release/seere-$channel-Setup.exe" "$bundle/seere-$version-$platform-setup.exe"
else
    # Reuse the existing app assembly, including icon, DuckDB install name and bundle ID.
    export CARGO_TARGET_DIR="$PWD/target"
    SEERE_MAC_UPDATER=1 bash packaging/macos/build.sh
    python3 tools/notices.py "$target" --updater --output builds/THIRD-PARTY-NOTICES.txt "$@"
    app=$stage/seere.app
    identity=${SEERE_APP_IDENTITY:--}
    if [[ $identity != - ]]; then
        : "${SEERE_NOTARY_PROFILE:?Set a notarytool keychain profile}"
        SEERE_MAC_BUNDLE_OUT="$app" bash packaging/macos/package.sh --sign "$identity"
        common+=(--notaryProfile "$SEERE_NOTARY_PROFILE")
    else
        [[ ${SEERE_PUBLIC_RELEASE:-0} != 1 ]] || fail "Set SEERE_APP_IDENTITY for signed packages"
        SEERE_MAC_BUNDLE_OUT="$app" bash packaging/macos/package.sh
    fi
    # Sign the new helper and app after packaging. DuckDB was signed above.
    vpk "${common[@]}" --packDir "$app" --mainExe seere --noInst \
        --signAppIdentity="$identity" --signDisableDeep --signEntitlements packaging/velopack/seere.entitlements
    volume=$stage/volume
    mkdir "$volume"
    ditto -x -k "$release/seere-$channel-Portable.zip" "$volume"
    [[ -x $volume/seere.app/Contents/MacOS/UpdateMac ]] || fail "Missing Mac updater"
    codesign --verify --deep --strict "$volume/seere.app"
    ln -s /Applications "$volume/Applications"
    image="$bundle/seere-$version-$platform.dmg"
    hdiutil create -volname seere -srcfolder "$volume" -fs HFS+ -format UDZO "$image"
    if [[ $identity != - ]]; then
        codesign --sign "$identity" --timestamp "$image"
        codesign --verify --verbose=2 "$image"
        xcrun notarytool submit "$image" --keychain-profile "$SEERE_NOTARY_PROFILE" --wait
        xcrun stapler staple "$image"
        xcrun stapler validate "$image"
    fi
    hdiutil verify "$image"
fi
python3 packaging/velopack/check.py "$release" "$bundle" "$version" "$runtime"
mv "$bundle" "$out"
echo "Created $out"
