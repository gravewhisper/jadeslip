#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH \
    APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract bundle.macOS.minimumSystemVersion raw app/tauri.bundle.json)
export MACOSX_DEPLOYMENT_TARGET
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p app/binaries
for arch in aarch64 x86_64; do
    cargo build --release --locked -p jadeslip-worker --target $arch-apple-darwin
    install -m 755 target/$arch-apple-darwin/release/jadeslip-worker app/binaries/jadeslip-worker-$arch-apple-darwin
done
lipo -create -output app/binaries/jadeslip-worker-universal-apple-darwin \
    app/binaries/jadeslip-worker-aarch64-apple-darwin app/binaries/jadeslip-worker-x86_64-apple-darwin
cd app
cargo tauri build --target universal-apple-darwin --bundles app --config tauri.bundle.json -- --locked
cd ..
app=target/universal-apple-darwin/release/bundle/macos/Jadeslip.app
codesign --verify --deep --strict "$app"
rm -rf target/macos
mkdir -p target/macos/stage
ditto "$app" target/macos/stage/Jadeslip.app
ln -s /Applications target/macos/stage/Applications
hdiutil create -volname Jadeslip -srcfolder target/macos/stage -fs HFS+ -format UDZO -ov \
    "target/macos/Jadeslip_${version}_universal.dmg"
rm -rf target/macos/stage
hdiutil verify "target/macos/Jadeslip_${version}_universal.dmg"
(cd target/macos && shasum -a 256 -- *.dmg > SHA256SUMS)
ls -l target/macos
