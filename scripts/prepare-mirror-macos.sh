#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
build="${RSCRCPY_MIRROR_BUILD:-$root/src-tauri/target/mirror-ffmpeg}"
revision=bfc1195a2bc9b3d88cd4d1fddfb23193a6ef08ee
target=${RSCRCPY_TARGET_TRIPLE:-$(rustc -vV | sed -n 's/^host: //p')}
case "$target" in
  aarch64-apple-darwin) architecture=arm64 ;;
  x86_64-apple-darwin) architecture=x86_64 ;;
  *) printf '不支持的 Rust 投屏构建目标：%s\n' "$target" >&2; exit 1 ;;
esac

cache_key="$revision $target $(shasum -a 256 "$0" | cut -d ' ' -f 1)"
if [[ -f "$build/install/build-key" && $(cat "$build/install/build-key") == "$cache_key" && -f "$build/install/lib/libavcodec.61.dylib" ]]; then
  exit 0
fi

printf '正在构建 Rust 投屏所需的 FFmpeg 7.1.6（%s）…\n' "$target"
mkdir -p "$build"
work=$(mktemp -d "$build/work.XXXXXX")
trap 'rm -rf "$work"' EXIT
git -C "$work" init --quiet source
git -C "$work/source" fetch --quiet --depth=1 https://github.com/FFmpeg/FFmpeg.git "$revision"
git -C "$work/source" checkout --quiet --detach "$revision"

mkdir "$work/compile"
cd "$work/compile"
export MACOSX_DEPLOYMENT_TARGET=11.0
"$work/source/configure" --prefix="$work/install" \
  --arch="$architecture" --target-os=darwin --enable-cross-compile \
  --cc=clang --extra-cflags="-arch $architecture" --extra-ldflags="-arch $architecture" \
  --install-name-dir=@rpath --disable-autodetect --disable-everything \
  --enable-avcodec --enable-avformat --enable-swscale --enable-decoder=h264 \
  --enable-shared --disable-static --disable-programs --disable-doc --disable-x86asm \
  --disable-avdevice --disable-avfilter --disable-swresample --disable-network
make -s -j"$(sysctl -n hw.logicalcpu)"
make -s install
cp "$work/source/COPYING.LGPLv2.1" "$work/install/"
printf '%s\n' "$cache_key" > "$work/install/build-key"
rm -rf "$build/install"
mv "$work/install" "$build/install"
