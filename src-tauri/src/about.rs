use super::*;

pub(super) const REPO: &str = "https://github.com/jyy2luck/rscrcpy";
const NOTICES: &[(&str, &str, &str)] = &[
    ("Rscrcpy · Apache-2.0", REPO, include_str!("../../LICENSE")),
    (
        "scrcpy · Apache-2.0",
        "https://github.com/Genymobile/scrcpy/tree/v5.2",
        include_str!("../../licenses/scrcpy.txt"),
    ),
    (
        "FFmpeg 与 libusb · LGPL-2.1-or-later",
        "https://github.com/Genymobile/scrcpy/tree/v5.2/app/deps",
        include_str!("../../licenses/COPYING.LGPLv2.1"),
    ),
    #[cfg(any(
        windows,
        target_os = "macos",
        all(target_os = "linux", target_arch = "x86_64")
    ))]
    (
        "Android Platform-Tools · 第三方声明",
        "https://developer.android.com/tools/releases/platform-tools",
        {
            #[cfg(windows)]
            {
                include_str!("../../licenses/NOTICE-win.txt")
            }
            #[cfg(target_os = "macos")]
            {
                include_str!("../../licenses/NOTICE-darwin.txt")
            }
            #[cfg(target_os = "linux")]
            {
                include_str!("../../licenses/NOTICE-linux.txt")
            }
        },
    ),
    (
        "SDL · Zlib",
        "https://github.com/libsdl-org/SDL",
        include_str!("../../licenses/SDL.txt"),
    ),
    (
        "dav1d · BSD-2-Clause",
        "https://code.videolan.org/videolan/dav1d",
        include_str!("../../licenses/dav1d.txt"),
    ),
    (
        "其他第三方声明与源码",
        REPO,
        include_str!("../../THIRD_PARTY_NOTICES.md"),
    ),
];

fn link(ui: &mut Ui<'_>, label: &str, url: &str) {
    if ui
        .button(label)
        .small()
        .link()
        .icon_end(IconName::ExternalLink)
        .clicked()
    {
        if let Err(error) = open_path(url) {
            ui.toast(format!("无法打开链接：{error}")).danger();
        }
    }
}

impl NativeApp {
    pub(super) fn draw_about(&self, ui: &mut Ui<'_>) {
        ui.scroll()
            .fill()
            .scrollbar_gutter()
            .gap(12)
            .children(|ui| {
                ui.card().p(18).children(|ui| {
                    ui.row().w_fill().gap(16).children(|ui| {
                        ui.image(&self.icon).size(64, 64);
                        ui.column().gap(4).children(|ui| {
                            ui.row().gap(10).children(|ui| {
                                ui.title("Rscrcpy").text_size(22);
                                ui.badge(format!("v{}", self.runtime.version));
                            });
                            let os = match env::consts::OS {
                                "windows" => "Windows",
                                "macos" => "macOS",
                                _ => "Linux",
                            };
                            let arch = match env::consts::ARCH {
                                "x86_64" => "x64",
                                "aarch64" => "ARM64",
                                arch => arch,
                            };
                            ui.text(format!("Android 工作空间  ·  {os} {arch}")).muted();
                        });
                        ui.spacer();
                        link(ui, "GitHub", REPO);
                        link(ui, "反馈问题", "https://github.com/jyy2luck/rscrcpy/issues");
                    });
                });
                ui.card().p(18).gap(6).children(|ui| {
                    ui.heading("开源许可与致谢");
                    ui.text("感谢以下开源项目为 Rscrcpy 提供支持。").muted();
                    for &(title, url, text) in NOTICES {
                        ui.separator();
                        ui.collapsible(title).children(|ui| {
                            ui.row().w_fill().children(|ui| {
                                link(ui, "项目主页", url);
                                ui.spacer();
                                if ui.button("复制全文").icon(IconName::Copy).small().clicked()
                                {
                                    ui.copy_text(text);
                                    ui.toast("已复制全文").success();
                                }
                            });
                            // The platform notice exceeds 20,000 lines. Index it only while expanded.
                            let lines =
                                ui.local(title, || Arc::new(text.lines().collect::<Vec<_>>()));
                            ui.list(lines.len())
                                .estimated_row_height(18)
                                .h(210)
                                .bordered()
                                .rounded_md()
                                .scrollbar_gutter()
                                .show(|ui, i| {
                                    ui.text(if lines[i].is_empty() { " " } else { lines[i] })
                                        .mono()
                                        .text_size(12)
                                        .w_fill();
                                });
                        });
                    }
                });
            });
    }
}
