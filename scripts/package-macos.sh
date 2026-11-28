#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH \
    APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract bundle.macOS.minimumSystemVersion raw app/tauri.bundle.json)
export MACOSX_DEPLOYMENT_TARGET
stamp=$(mktemp)
trap 'rm -f "$stamp"' EXIT
mkdir -p app/binaries
for arch in aarch64 x86_64; do
    cargo build --release --locked -p jadeslip-worker --target $arch-apple-darwin
    install -m 755 target/$arch-apple-darwin/release/jadeslip-worker app/binaries/jadeslip-worker-$arch-apple-darwin
done
lipo -create -output app/binaries/jadeslip-worker-universal-apple-darwin \
    app/binaries/jadeslip-worker-aarch64-apple-darwin app/binaries/jadeslip-worker-x86_64-apple-darwin
cd app
cargo tauri build --target universal-apple-darwin --bundles app,dmg --config tauri.bundle.json "$@" -- --locked
cd ..
bundle=target/universal-apple-darwin/release/bundle
rm -rf target/macos
mkdir -p target/macos
find "$bundle/dmg" -maxdepth 1 -name '*.dmg' -newer "$stamp" -exec cp {} target/macos/ \;
(cd target/macos && shasum -a 256 -- *.dmg > SHA256SUMS)
ls -l target/macos
