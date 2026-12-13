#!/bin/bash
# Run from the repository root after build.sh and dependency notice generation.
# A static DuckDB build also works if its OUT_DIR/seere.png is in builds/.
# --sign requests a secure timestamp. Notarization and publication are separate.
set -euo pipefail

fail() {
    echo "package.sh: $*" >&2
    exit 1
}

identity=-
if [[ $# -eq 2 && $1 == --sign && $2 == "Developer ID Application: "?* ]]; then
    identity=$2
elif [[ $# -ne 0 ]]; then
    fail "usage: bash packaging/macos/package.sh [--sign 'Developer ID Application: Name (TEAMID)']"
fi

[[ $(uname -s) == Darwin ]] || fail "macOS is required"
binary=target/aarch64-apple-darwin/release/seere
notices=builds/THIRD-PARTY-NOTICES.txt
icon=builds/seere.png
for input in Cargo.toml "$binary" "$icon" "$notices"; do
    [[ -s $input ]] || fail "missing or empty input: $input"
done

version=$(awk -F '"' '
    /^\[/ { package_section = ($0 ~ /^\[package\]/) }
    package_section && /^version[[:space:]]*=/ { print $2; exit }
' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "expected a numeric package version"
[[ $(lipo -archs "$binary") == arm64 ]] || fail "expected an arm64 executable"
# otool lists the dylib's own install name first, followed by its dependencies.
non_system_links() {
    otool -L "$1" | awk '
        NR > 1 && $1 !~ /^\/(usr\/lib|System\/Library)\// {
            sub(/^[[:space:]]+/, "")
            sub(/ \(compatibility version .*/, "")
            print
        }
    '
}

sign_code() {
    if [[ $identity == - ]]; then
        codesign --force --sign - --timestamp=none "$1"
    else
        codesign --force --sign "$identity" --options runtime --timestamp "$1"
    fi
    codesign --verify --strict --verbose=2 "$1"
}

temp=$(mktemp -d builds/.macos.XXXXXXXX)
trap 'rm -rf "$temp"' EXIT
stage=$temp/volume
app=$stage/seere.app
contents=$app/Contents
resources=$contents/Resources
iconset=$temp/seere.iconset
mkdir -p "$contents/MacOS" "$resources" "$iconset"
executable=$contents/MacOS/seere
install -m 755 "$binary" "$executable"

links=$(non_system_links "$executable")
if [[ -n $links ]]; then
    [[ $links == @rpath/libduckdb.dylib ]] || fail "unexpected app dependencies: $links"
    mkdir "$contents/Frameworks"
    library=$contents/Frameworks/libduckdb.dylib
    install -m 755 target/aarch64-apple-darwin/duckdb/libduckdb.dylib "$library"
    [[ $(lipo -archs "$library") == arm64 ]] || fail "expected arm64 DuckDB"
    [[ $(non_system_links "$library") == "$links" ]] || fail "unexpected DuckDB dependencies"
    bundled=@executable_path/../Frameworks/libduckdb.dylib
    install_name_tool -change "$links" "$bundled" "$executable"
    [[ $(non_system_links "$executable") == "$bundled" ]] || fail "DuckDB path not updated"
    sign_code "$library"
fi

cp "$notices" "$resources/"
if [[ -f LICENSE ]]; then
    cp LICENSE "$resources/"
fi
ln -s /Applications "$stage/Applications"

for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$icon" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$icon" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$resources/seere.icns"

cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>jp.tokyorightsservice.seere</string>
    <key>CFBundleName</key><string>seere</string>
    <key>CFBundleExecutable</key><string>seere</string>
    <key>CFBundleIconFile</key><string>seere.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist"

if [[ $identity == - ]]; then
    echo "Local testing only. Ad hoc app signature, unsigned disk image, no notarization."
else
    echo "Developer ID signing requested. Notarization is still required before distribution."
fi
sign_code "$app"

# Velopack adds its own updater to this bundle before the final DMG is created.
if [[ -n ${SEERE_MAC_BUNDLE_OUT:-} ]]; then
    [[ ! -e $SEERE_MAC_BUNDLE_OUT ]] || fail "App bundle destination exists"
    mv "$app" "$SEERE_MAC_BUNDLE_OUT"
    exit 0
fi

image=$temp/seere.dmg
hdiutil create -volname seere -srcfolder "$stage" -fs HFS+ -format UDZO "$image"
if [[ $identity != - ]]; then
    codesign --sign "$identity" --timestamp "$image"
    codesign --verify --verbose=2 "$image"
fi
hdiutil verify "$image"
output=builds/seere-$version-macos-arm64.dmg
mv "$image" "$output"
echo "Created $output"
