use super::{about::REPO, *};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{io, process::Command};
use tempfile::TempDir;

type Checked<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn curl(url: &str) -> Command {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(
            PathBuf::from(env::var_os("SystemRoot").unwrap_or_default()).join("System32/curl.exe"),
        );
        cmd.creation_flags(0x08000000);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args([
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--connect-timeout",
        "10",
        "--max-time",
        "20",
        url,
    ]);
    cmd
}

fn output(cmd: &mut Command) -> Checked<String> {
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(format!(
            "{} 执行失败 ({})",
            cmd.get_program().to_string_lossy(),
            out.status
        )
        .into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

fn newer(tag: &str, current: &str) -> Checked<bool> {
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))?;
    Ok(version.pre.is_empty() && version.cmp_precedence(&Version::parse(current)?).is_gt())
}

fn latest() -> Checked<Option<String>> {
    // GitHub redirects to the releases list when there are only pre-releases.
    let releases = format!("{REPO}/releases");
    let url = output(curl(&format!("{releases}/latest")).args([
        "-I",
        "-o",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
        "-w",
        "%{url_effective}",
    ]))?;
    if url == releases {
        return Ok(None);
    }
    let tag = url
        .strip_prefix(&format!("{releases}/tag/"))
        .ok_or("GitHub 发布地址异常")?;
    Ok(newer(tag, env!("CARGO_PKG_VERSION"))?.then(|| tag.to_owned()))
}

fn asset() -> Checked<&'static str> {
    match (env::consts::OS, env::consts::ARCH) {
        ("macos", "aarch64" | "x86_64") => Ok("Rscrcpy-mac.zip"),
        ("windows", "x86_64") => Ok("Rscrcpy-win.zip"),
        ("linux", "x86_64") => Ok("Rscrcpy-linux-x64.tar.gz"),
        ("linux", "aarch64") => Ok("Rscrcpy-linux-arm64.tar.gz"),
        _ => Err("当前平台没有更新包".into()),
    }
}

fn download(tag: &str, dir: &Path, progress: impl Fn(String)) -> Checked<()> {
    let name = asset()?;
    let url = format!("{REPO}/releases/download/{tag}/{name}");
    let checksum = output(&mut curl(&format!("{url}.sha256")))?;
    let expected = checksum
        .split_whitespace()
        .next()
        .ok_or("缺少 SHA-256 校验值")?;
    let headers = output(curl(&url).arg("-I"))?;
    let size = headers
        .lines()
        .rev()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<u64>().ok())
                .flatten()
        })
        .filter(|n| *n > 0);
    let archive = dir.join(name);
    let mut child = curl(&url)
        .args(["--max-time", "600", "-o"])
        .arg(&archive)
        .spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(format!("下载失败 ({status})").into());
            }
            break;
        }
        let n = archive.metadata().map_or(0, |m| m.len());
        progress(match size {
            Some(total) => format!("下载中 {}%", (100 * n / total).min(99)),
            None => format!("下载中 {:.1} MB", n as f64 / 1048576.),
        });
        thread::sleep(Duration::from_millis(250));
    }
    progress("正在校验".into());
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(&archive)?, &mut hash)?;
    if format!("{:x}", hash.finalize()) != expected {
        return Err("更新包 SHA-256 校验失败".into());
    }
    #[cfg(target_os = "macos")]
    {
        output(
            Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(archive)
                .arg(dir),
        )?;
        output(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(dir.join("Rscrcpy.app")),
        )?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(windows)]
        let mut tar = {
            use std::os::windows::process::CommandExt;
            let mut cmd = Command::new(
                PathBuf::from(env::var_os("SystemRoot").unwrap_or_default())
                    .join("System32/tar.exe"),
            );
            cmd.creation_flags(0x08000000);
            cmd
        };
        #[cfg(not(windows))]
        let mut tar = Command::new("/usr/bin/tar");
        output(tar.arg("-xf").arg(archive).arg("-C").arg(dir))?;
    }
    fs::remove_file(dir.join(name))?;
    Ok(())
}

pub(super) struct Package {
    dir: TempDir,
    exe: PathBuf,
}

impl Package {
    fn prepare(exe: PathBuf, tag: &str, progress: impl Fn(String)) -> Checked<Self> {
        let parent = if cfg!(target_os = "macos") {
            exe.ancestors()
                .nth(3)
                .filter(|p| {
                    p.extension().is_some_and(|x| x == "app")
                        && p.join("Contents/MacOS/rscrcpy") == exe
                })
                .and_then(Path::parent)
        } else {
            exe.parent().filter(|p| {
                p.join(format!("rscrcpy{}", env::consts::EXE_SUFFIX)) == exe
                    && p.join("tools/scrcpy-server").is_file()
            })
        }
        .ok_or("请使用 GitHub 发布的完整安装包进行自更新")?;
        let dir = tempfile::Builder::new()
            .prefix(".rscrcpy-")
            .tempdir_in(parent)?;
        download(tag, dir.path(), progress)?;
        #[cfg(not(target_os = "macos"))]
        {
            let root = dir.path().join("Rscrcpy");
            if !root.join(exe.file_name().unwrap()).is_file()
                || !root.join("tools/scrcpy-server").is_file()
            {
                return Err("更新包缺少主程序或设备工具".into());
            }
        }
        Ok(Self { dir, exe })
    }

    fn install(&self) -> Checked<std::process::Child> {
        let stage = self.dir.path();
        let parent = stage.parent().unwrap();
        let backup = tempfile::tempdir_in(parent)?;
        #[cfg(target_os = "macos")]
        let files = [(
            stage.join("Rscrcpy.app"),
            self.exe.ancestors().nth(3).unwrap().to_owned(),
        )];
        #[cfg(not(target_os = "macos"))]
        let files = if cfg!(windows) {
            ["tools", "rscrcpy-mirror.exe", "rscrcpy.exe"].as_slice()
        } else {
            ["tools", "rscrcpy-mirror", "icon.png", "rscrcpy"].as_slice()
        }
        .iter()
        .map(|name| (stage.join("Rscrcpy").join(name), parent.join(name)))
        .filter(|(src, _)| src.exists())
        .collect::<Vec<_>>();
        let mut moved = Vec::new();
        let mut rename = |from: &Path, to: &Path| -> io::Result<()> {
            fs::rename(from, to)?;
            moved.push((from.to_owned(), to.to_owned()));
            Ok(())
        };
        let result = (|| {
            for (src, dst) in &files {
                if dst.try_exists()? {
                    rename(dst, &backup.path().join(dst.file_name().unwrap()))?;
                }
                rename(src, dst)?;
            }
            Command::new(&self.exe).spawn()
        })();
        if let Err(e) = result {
            for (from, to) in moved.into_iter().rev() {
                if fs::rename(to, from).is_err() {
                    return Err(format!("恢复失败，旧版保存在 {}", backup.keep().display()).into());
                }
            }
            return Err(e.into());
        }
        Ok(result?)
    }
}

pub(super) enum Update {
    Start,
    Idle,
    Checking(bool),
    Available(String),
    Downloading(String),
    Ready(String, Package),
}

impl NativeApp {
    pub(super) fn update_status(&mut self, ui: &mut Ui<'_>) {
        let clicked = ui
            .button(format!("v{}", self.runtime.version))
            .small()
            .ghost()
            .aria_label("检查更新")
            .clicked();
        match &self.update {
            Update::Start | Update::Idle if clicked || matches!(self.update, Update::Start) => {
                self.update = Update::Checking(clicked);
                self.spawn(ui, move |_| {
                    UiEvent::Checked(latest().map_err(|e| e.to_string()))
                });
            }
            Update::Checking(_) => {
                if clicked {
                    self.update = Update::Checking(true);
                }
                ui.text("检查中…").muted().text_size(12);
            }
            Update::Downloading(label) => {
                ui.text(label).muted().text_size(12);
            }
            Update::Available(_) | Update::Ready(..) => {
                let label = if matches!(self.update, Update::Ready(..)) {
                    "重启并更新"
                } else {
                    "↑ 有新版本"
                };
                if ui.button(label).link().small().clicked() || clicked {
                    ui.open_dialog("update");
                }
            }
            _ => {}
        }
    }

    pub(super) fn update_dialog(&mut self, ui: &mut Ui<'_>) {
        ui.dialog("update").title("Rscrcpy 更新").children(|ui| {
            let (Update::Available(tag) | Update::Ready(tag, _)) = &self.update else {
                return;
            };
            ui.text(format!(
                "当前版本 v{}    新版本 {tag}",
                self.runtime.version
            ));
            if ui.button("查看 GitHub 更新日志").link().clicked() {
                if let Err(e) = open_path(&format!("{REPO}/releases/tag/{tag}")) {
                    self.error = Some(e);
                }
            }
            let tag = tag.clone();
            let ready = matches!(self.update, Update::Ready(..));
            let busy = self.task_count() > 0 || self.sessions.iter().any(SessionInfo::active);
            if ready && busy {
                ui.text("请先结束投屏、录屏和传输任务。");
            }
            ui.row().w_fill().children(|ui| {
                ui.spacer();
                if ui.button("稍后").ghost().clicked() {
                    ui.close_dialog("update");
                }
                if ui
                    .button(if ready {
                        "确认重启并更新"
                    } else {
                        "下载更新"
                    })
                    .disabled(ready && busy)
                    .clicked()
                {
                    ui.close_dialog("update");
                    if ready {
                        self.flush_settings();
                        if self.error.is_some() {
                            return;
                        }
                        let Update::Ready(_, package) = &self.update else {
                            return;
                        };
                        match package.install() {
                            Ok(_) => {
                                self.cancel_qr();
                                ui.quit();
                            }
                            Err(e) => self.error = Some(format!("安装更新失败：{e}")),
                        }
                    } else {
                        self.update = Update::Downloading("准备下载".into());
                        let sender = self.sender.clone();
                        let waker = ui.waker();
                        self.spawn(ui, move |_| {
                            let result =
                                env::current_exe()
                                    .map_err(|e| e.to_string())
                                    .and_then(|exe| {
                                        Package::prepare(exe, &tag, |label| {
                                            let _ = sender.send(UiEvent::Progress(label));
                                            waker.wake();
                                        })
                                        .map_err(|e| e.to_string())
                                    });
                            UiEvent::Downloaded(tag, result)
                        });
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_only() {
        assert!(newer("v0.10.0", "0.9.0").unwrap());
        for tag in ["v0.1.0", "v0.1.0+build", "0.0.9", "v1.0.0-beta.1"] {
            assert!(!newer(tag, "0.1.0").unwrap());
        }
        assert!(newer("../test", "0.1.0").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Downloads and launches a real GitHub release in a temporary app bundle"]
    fn github_package() -> Checked<()> {
        eprintln!("latest: {:?}", latest()?);
        let root = tempfile::tempdir()?;
        let exe = root.path().join("Test Copy.app/Contents/MacOS/rscrcpy");
        fs::create_dir_all(exe.parent().unwrap())?;
        fs::write(&exe, "old")?;
        let package = Package::prepare(exe.clone(), "v0.1.0-beta.1", |label| eprintln!("{label}"))?;
        let mut child = package.install()?;
        thread::sleep(Duration::from_secs(2));
        assert_eq!(child.try_wait()?, None);
        child.kill()?;
        child.wait()?;
        assert!(exe.metadata()?.len() > 100000);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn failed_restart_restores_original() -> Checked<()> {
        let root = tempfile::tempdir()?;
        let dir = tempfile::tempdir_in(root.path())?;
        let exe = root.path().join("Rscrcpy.app/Contents/MacOS/rscrcpy");
        fs::create_dir_all(exe.parent().unwrap())?;
        fs::write(&exe, "old")?;
        fs::create_dir(dir.path().join("Rscrcpy.app"))?;
        let package = Package { dir, exe };
        assert!(package.install().is_err());
        assert_eq!(fs::read_to_string(&package.exe)?, "old");
        Ok(())
    }

    #[test]
    fn footer_opens_update_dialog() {
        use crate::ui_tests::{click, fixture, visible};
        let root = tempfile::tempdir().unwrap();
        let mut app = fixture(root.path());
        app.sender
            .send(UiEvent::Checked(Ok(Some("v0.2.0".into()))))
            .unwrap();
        let mut ctx = cpui::Context::new(options("Rscrcpy").themes.0);
        let mut target = cpui::Offscreen::new(780., 580., 1.).unwrap();
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        click(&mut app, &mut ctx, &mut target, "↑ 有新版本");
        assert!(visible(&ctx, "下载更新"));
        click(&mut app, &mut ctx, &mut target, "稍后");
        assert!(visible(&ctx, "↑ 有新版本"));
    }
}
