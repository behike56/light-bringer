#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

profile=release
output=target/macos
if (( $# > 1 )); then
    echo "Choose one of --debug or --notarize" >&2
    exit 2
fi
mode=${1:-}
case "$mode" in
    '') ;;
    --debug) profile=dev; output=target/macos-debug ;;
    --notarize)
        : "${DEVELOPER_ID_APPLICATION:?Set your Developer ID Application identity}"
        : "${NOTARY_PROFILE:?Set your notarytool keychain profile}"
        output=target/macos-notarized
        ;;
    *) echo "Usage: $0 [--debug | --notarize]" >&2; exit 2 ;;
esac

version=${APP_VERSION:-$(cargo +stable metadata --locked --format-version 1 --no-deps | plutil -extract packages.0.version raw -)}
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Invalid app version: $version (expected X.Y.Z)" >&2
    exit 2
fi

cargo +stable build --locked --profile "$profile" --target-dir target --bin light-bringer
binary=target/${profile/dev/debug}/light-bringer
if [[ $(lipo -archs "$binary") != arm64 ]]; then
    echo "Expected a macOS arm64 executable" >&2
    exit 1
fi

work=$(mktemp -d target/package.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
name="Light Bringer.app"
app="$work/$name"
archive=light-bringer-macos-arm64.zip
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/AppIcon.iconset"
install -m 755 "$binary" "$app/Contents/MacOS/light-bringer"
plist="$app/Contents/Info.plist"
cp macos/Info.plist "$plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert CFBundleVersion -string "$version" "$plist"
plutil -lint "$plist"

swift -module-cache-path target/swift-cache macos/render-icon.swift "$work/AppIcon.iconset"
iconutil -c icns "$work/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"

if [[ $mode == --notarize ]]; then
    codesign --force --sign "$DEVELOPER_ID_APPLICATION" --options runtime --timestamp "$app"
    ditto -c -k --keepParent --sequesterRsrc "$app" "$work/submission.zip"
    xcrun notarytool submit "$work/submission.zip" --keychain-profile "$NOTARY_PROFILE" \
        --wait --output-format json | tee "$work/result.json"
    [[ $(plutil -extract status raw "$work/result.json") == Accepted ]]
    xcrun stapler staple "$app"
else
    codesign --force --sign - "$app"
fi

# Check the archive as received, including its executable bit and sealed resources.
ditto -c -k --keepParent --sequesterRsrc "$app" "$work/$archive"
ditto -x -k "$work/$archive" "$work/expanded"
expanded="$work/expanded/$name"
codesign --verify --strict --verbose "$expanded"
"$expanded/Contents/MacOS/light-bringer" neo4j --help > /dev/null
if [[ $mode == --notarize ]]; then
    xcrun stapler validate "$expanded"
    spctl --assess --type execute --verbose "$expanded"
fi

mkdir -p "$output"
if [[ -d "$output/$name" ]]; then
    mv "$output/$name" "$work/previous.app"
fi
mv "$app" "$work/$archive" "$output/"
printf '%s\n' "$output/$name" "$output/$archive"
