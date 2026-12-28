#!/bin/bash
# Construit target/ArloTV.dmg : une app pour les Mac Apple Silicon et Intel.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(cargo metadata --no-deps --format-version 1 | plutil -extract packages.0.version raw -)
cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin

# Dossier neuf à chaque fois, que macOS efface de lui-même après quelques jours.
work=$(mktemp -d)
app="$work/ArloTV/ArloTV.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/ArloTV" \
    target/aarch64-apple-darwin/release/ArloTV target/x86_64-apple-darwin/release/ArloTV
sed "s/VERSION/$version/" macos/Info.plist > "$app/Contents/Info.plist"
cp macos/ArloTV.icns vendor/LICENSE.* assets/Geist-OFL.txt "$app/Contents/Resources/"
# Signature locale, sans certificat Apple : les Mac Apple Silicon refusent un programme non signé.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ln -s /Applications "$work/ArloTV/Applications"

# Sur les machines de la CI, `hdiutil create` échoue parfois (« Resource busy ») : on insiste.
for attempt in 1 2 3 4 5; do
    hdiutil create -quiet -ov -fs HFS+ -format ULFO -volname ArloTV -srcfolder "$work/ArloTV" target/ArloTV.dmg && break
    [ "$attempt" -lt 5 ]
    sleep 5
done

# Une copie qui abîmerait la signature ferait dire à macOS que l'app est endommagée.
mkdir "$work/volume"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/volume" target/ArloTV.dmg
codesign --verify --strict "$work/volume/ArloTV.app" && valid=yes || valid=no
hdiutil detach -quiet -force "$work/volume"
[ "$valid" = yes ]
ls -l target/ArloTV.dmg
