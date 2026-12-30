#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

rustup target add aarch64-apple-darwin x86_64-apple-darwin
for arch in aarch64 x86_64; do
  RSCRCPY_TARGET_TRIPLE="$arch-apple-darwin" cargo run --locked --manifest-path scripts/Cargo.toml -- --package
done

cd scripts/target/dist
stage=$(mktemp -d "$PWD"/universal.XXXXXX)
trap 'rm -rf "$stage"' EXIT
app="$stage/Rscrcpy.app"
ditto mac-arm64/Rscrcpy.app "$app"
for binary in MacOS/rscrcpy Resources/tools/scrcpy; do
  lipo -create "mac-arm64/Rscrcpy.app/Contents/$binary" "mac-x64/Rscrcpy.app/Contents/$binary" -output "$app/Contents/$binary"
  codesign --force --sign - "$app/Contents/$binary"
done
# Platform-Tools already ships a universal adb.
for binary in MacOS/rscrcpy Resources/tools/{scrcpy,adb}; do
  lipo "$app/Contents/$binary" -verify_arch arm64
  lipo "$app/Contents/$binary" -verify_arch x86_64
done
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"
mkdir -p mac
ditto -c -k --keepParent "$app" "$stage/Rscrcpy-mac.zip"
mv "$stage/Rscrcpy-mac.zip" mac/
cd mac
shasum -a 256 Rscrcpy-mac.zip > Rscrcpy-mac.zip.sha256
