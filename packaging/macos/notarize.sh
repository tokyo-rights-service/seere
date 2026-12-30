#!/bin/bash
# Notarize a signed seere DMG in place. Never publish it.
set -euo pipefail

: "${SEERE_NOTARY_PROFILE:?Set the notarytool keychain profile name}"
image=${1:?Supply the signed seere DMG}
[[ $# -le 2 && -f $image && $image == *.dmg ]] || exit 1

# Reject ad hoc and unsigned test images before sending anything to Apple.
requirement='anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists'
codesign --verify --strict -R="$requirement" "$image"
hdiutil verify "$image"
notary() {
    xcrun notarytool "$@" --keychain-profile "$SEERE_NOTARY_PROFILE" --output-format json
}
if [[ $# == 2 ]]; then
    submission=${2:?Expected the original submission UUID}
else
    receipt=$(notary submit "$image" --no-wait)
    submission=$(plutil -extract id raw -o - - <<< "$receipt")
fi
echo "Waiting for Apple notarization: $submission"
result=$(notary wait "$submission") || { echo "$result" >&2; exit 1; }
echo "$result"
[[ $(plutil -extract status raw -o - - <<< "$result") == Accepted ]] || exit 1

xcrun stapler staple "$image"
xcrun stapler validate "$image"
codesign --verify --strict -R="$requirement" "$image"
spctl --assess --type open --context context:primary-signature --verbose=2 "$image"

mount=$(mktemp -d)
trap 'rmdir "$mount"' EXIT
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$image"
trap 'hdiutil detach "$mount" && rmdir "$mount"' EXIT
codesign --verify --deep --strict -R="$requirement" "$mount/seere.app"
spctl --assess --type execute --verbose=2 "$mount/seere.app"
