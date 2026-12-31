# Rscrcpy 第三方声明

Rscrcpy 使用以下开源组件。可在「设置 → 关于」离线查看对应平台的许可证全文。

| 组件与来源 | 许可与说明 |
| --- | --- |
| [CPUI 0.4.3](https://crates.io/crates/cpui/0.4.3) | Apache-2.0，见 `LICENSE` |
| [scrcpy 5.2 客户端和服务端](https://github.com/Genymobile/scrcpy/tree/v5.2) | Apache-2.0，Genymobile、Romain Vimont，见 `licenses/scrcpy.txt`。Rscrcpy 替换了 Windows 客户端图标资源和外部投屏图标。 |
| [adb 和 Windows USB 库](https://developer.android.com/tools/releases/platform-tools) | Android SDK Platform-Tools 37.0.4。各平台声明见 `licenses/NOTICE-win.txt`、`licenses/NOTICE-darwin.txt` 或 `licenses/NOTICE-linux.txt`。 |
| [SDL 3.4.22](https://github.com/libsdl-org/SDL/tree/release-3.4.22) | Zlib，Sam Lantinga，见 `licenses/SDL.txt` |
| [dav1d 1.5.5](https://code.videolan.org/videolan/dav1d/-/tree/1.5.5) | BSD-2-Clause，VideoLAN 和 dav1d 作者，见 `licenses/dav1d.txt` |

## LGPL 组件及源码

以下组件适用 LGPL-2.1-or-later。许可全文见「设置 → 关于 → FFmpeg 与 libusb」，仓库中位于 `licenses/COPYING.LGPLv2.1`。用户可按许可修改、替换相关库，并为调试这些修改进行逆向工程。

- scrcpy 官方构建使用 [FFmpeg 9.1 源码](https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz) 和 [libusb 1.0.30 源码](https://github.com/libusb/libusb/archive/refs/tags/v1.0.30.tar.gz)。各组件的下载校验值和编译选项见 [scrcpy 5.2 构建脚本](https://github.com/Genymobile/scrcpy/tree/v5.2/app/deps)。
- macOS 可选 Rust 投屏程序动态链接 [FFmpeg 7.1.6 对应源码](https://github.com/FFmpeg/FFmpeg/archive/bfc1195a2bc9b3d88cd4d1fddfb23193a6ef08ee.tar.gz)。构建参数见 Rscrcpy 对应版本的 `scripts/prepare-mirror-macos.sh`。

Linux ARM64 使用构建主机的 adb 和 scrcpy 客户端，版本和许可声明以主机安装的工具为准。
