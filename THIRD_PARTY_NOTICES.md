# Rscrcpy 第三方声明

Rscrcpy 参考 [Escrcpy](https://github.com/viarotel-org/escrcpy) 的功能设计。原项目版权归 viarotel 及相关权利人所有，适用 Apache-2.0。Rscrcpy 使用 Rust 和 CPUI 重构桌面端。

以下列出主要组件。具体内容随平台和构建选项变化。发布包中的文件路径以资源目录为起点，macOS 上为 `Rscrcpy.app/Contents/Resources/`，其他平台为 `Rscrcpy/`。

| 组件与来源 | 许可与说明 |
| --- | --- |
| [CPUI 0.4.3](https://crates.io/crates/cpui/0.4.3) | Apache-2.0，见 `LICENSE` |
| [scrcpy 4.1 客户端和服务端](https://github.com/Genymobile/scrcpy/tree/v4.1) | Apache-2.0，Genymobile、Romain Vimont，见 `licenses/scrcpy.txt`。Rscrcpy 替换了 Windows 客户端图标资源和外部投屏图标。 |
| [adb 和 Windows USB 库](https://developer.android.com/tools/releases/platform-tools) | 来自 scrcpy 官方包中的 Android SDK Platform-Tools 37.0.0。对应平台的完整上游声明见 `licenses/NOTICE-win.txt`、`licenses/NOTICE-darwin.txt` 或 `licenses/NOTICE-linux.txt`。声明也涵盖未随包提供的 SDK 工具。 |
| [SDL 3.4.12](https://github.com/libsdl-org/SDL/tree/release-3.4.12) 和可选 Rust 投屏使用的 [SDL 3.4.22](https://github.com/libsdl-org/SDL/tree/release-3.4.22) | Zlib，Sam Lantinga，见 `licenses/SDL.txt` |
| [dav1d 1.5.3](https://code.videolan.org/videolan/dav1d/-/tree/1.5.3) | BSD-2-Clause，VideoLAN 和 dav1d 作者，见 `licenses/dav1d.txt` |

## LGPL 组件及源码

以下组件适用 LGPL-2.1-or-later。许可全文见发布包的 `COPYING.LGPLv2.1`，仓库中位于 `licenses/COPYING.LGPLv2.1`。用户可按许可修改、替换相关库，并为调试这些修改进行逆向工程。

- scrcpy 官方构建使用 [FFmpeg 8.1.2 源码](https://ffmpeg.org/releases/ffmpeg-8.1.2.tar.xz) 和 [libusb 1.0.30 源码](https://github.com/libusb/libusb/archive/refs/tags/v1.0.30.tar.gz)。各组件的下载校验值和编译选项见 [scrcpy 4.1 构建脚本](https://github.com/Genymobile/scrcpy/tree/v4.1/app/deps)。
- macOS 可选 Rust 投屏程序动态链接 [FFmpeg 7.1.6 对应源码](https://github.com/FFmpeg/FFmpeg/archive/bfc1195a2bc9b3d88cd4d1fddfb23193a6ef08ee.tar.gz)。构建参数见 Rscrcpy 对应版本的 `scripts/prepare-mirror-macos.sh`。

Linux ARM64 使用构建主机上的 adb 和 scrcpy 客户端。上述官方预编译包的版本和声明不适用于这两个主机工具。其他平台自行构建的可选投屏程序所用系统库也可能不同。
