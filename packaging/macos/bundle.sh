#!/bin/sh
# Builds Barrette for macOS and puts it into an application bundle, target/Barrette.app.
#
#   packaging/macos/bundle.sh          for every Mac, with a disk image in target/dist
#   packaging/macos/bundle.sh quick    for this Mac only, without a disk image
#
# The bundle is signed for nobody in particular. With BARRETTE_IDENTITY, the name of a
# certificate in the keychain, it is signed for whoever that belongs to, and the way that
# Apple's notaries want it. With BARRETTE_NOTARY, they look at it. That has the options with
# which notarytool knows who asks, such as `--keychain-profile NAME`.
set -eu
cd "$(dirname "$0")/../.."

if [ "${1:-}" = quick ]; then
    kinds="$(uname -m)"
else
    kinds="arm64 x86_64"
fi
export MACOSX_DEPLOYMENT_TARGET=14.0
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
app=target/Barrette.app
work=target/bundle
rm -rf "$app" "$work"

for kind in $kinds; do
    target="$(echo "$kind" | sed 's/arm64/aarch64/')-apple-darwin"
    cargo build --release --locked --target "$target" -p barrette -p barrette-nowplaying
    mkdir -p "$work/$kind"
    cp "target/$target/release/barrette" "target/$target/release/libbarrette_nowplaying.dylib" "$work/$kind"
    # Older systems do not have what it translates with. There, it says so.
    swiftc -parse-as-library -O -target "$kind-apple-macos$MACOSX_DEPLOYMENT_TARGET" \
        -Xlinker -weak_framework -Xlinker Translation \
        helpers/translate.swift -o "$work/$kind/barrette-translate"
done

sign() {
    if [ "${BARRETTE_IDENTITY:-}" ]; then
        codesign --force --sign "$BARRETTE_IDENTITY" --options runtime --timestamp "$@"
    else
        codesign --force --sign - "$@"
    fi
}

# Has the notaries look at an archive or an image, which takes some minutes.
notarize() {
    # shellcheck disable=SC2086 # These are several words.
    xcrun notarytool submit "$1" $BARRETTE_NOTARY --wait --timeout 1h
}

# Makes one file for all of them and signs it.
place() {
    mkdir -p "$app/Contents/$2"
    lipo -create "$work"/*/"$1" -output "$app/Contents/$2/$1"
    sign "$app/Contents/$2/$1"
}
place libbarrette_nowplaying.dylib Frameworks
place barrette-translate Helpers
place barrette MacOS
mkdir -p "$app/Contents/Resources"
cp packaging/macos/barrette.icns "$app/Contents/Resources/"
sed "s/VERSION/$version/" packaging/macos/Info.plist > "$app/Contents/Info.plist"
sign ${BARRETTE_IDENTITY:+--entitlements packaging/macos/entitlements.plist} "$app"
codesign --verify --deep --strict "$app"
# Whatever cannot even say its version is not worth shipping.
test "$("$app/Contents/MacOS/barrette" version)" = "Barrette $version"
echo "$app"

[ "${1:-}" = quick ] && exit
if [ "${BARRETTE_NOTARY:-}" ]; then
    ditto -c -k --keepParent "$app" "$work/Barrette.zip"
    notarize "$work/Barrette.zip"
    # With their answer in it, it also starts where there is no connection. If they did not
    # like it, there is none, and this ends here.
    xcrun stapler staple "$app"
fi
mkdir -p target/dist "$work/image"
cp -R "$app" "$work/image/"
ln -s /Applications "$work/image/Applications"
image="target/dist/Barrette-$version-macos.dmg"
hdiutil create -quiet -volname Barrette -srcfolder "$work/image" -format ULFO -ov "$image"
if [ "${BARRETTE_IDENTITY:-}" ]; then
    sign "$image"
fi
if [ "${BARRETTE_NOTARY:-}" ]; then
    notarize "$image"
    xcrun stapler staple "$image"
fi
echo "$image"
