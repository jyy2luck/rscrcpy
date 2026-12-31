use editpe::{
    constants::{IMAGE_SUBSYSTEM_WINDOWS_GUI, PE_PTR_OFFSET},
    Image,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use zerocopy::IntoBytes;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BASE: &str = "https://github.com/Genymobile/scrcpy/releases/download/v5.2";
const OUT: &str = "scripts/target";
const ICONS: &str = "src-tauri/icons";

fn platform(triple: &str) -> Result<&'static str> {
    match triple {
        "aarch64-apple-darwin" => Ok("mac-arm64"),
        "x86_64-apple-darwin" => Ok("mac-x64"),
        "x86_64-pc-windows-msvc" | "x86_64-pc-windows-gnu" => Ok("win"),
        "x86_64-unknown-linux-gnu" | "x86_64-unknown-linux-musl" => Ok("linux-x64"),
        "aarch64-unknown-linux-gnu" | "aarch64-unknown-linux-musl" => Ok("linux-arm64"),
        _ => Err(format!("不支持的构建目标 {triple}").into()),
    }
}

fn run(cmd: &mut Command) -> Result<()> {
    if !cmd.status()?.success() {
        return Err(format!("执行失败 {cmd:?}").into());
    }
    Ok(())
}

fn output(cmd: &mut Command) -> Result<String> {
    let result = cmd.output()?;
    if !result.status.success() {
        return Err(format!(
            "执行失败 {cmd:?} {}",
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn digest(path: &Path) -> Result<String> {
    let text = if cfg!(windows) {
        output(
            Command::new("certutil")
                .arg("-hashfile")
                .arg(path)
                .arg("SHA256"),
        )?
    } else if cfg!(target_os = "macos") {
        output(Command::new("shasum").args(["-a", "256"]).arg(path))?
    } else {
        output(Command::new("sha256sum").arg(path))?
    };
    Ok(text
        .split_whitespace()
        .find(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("无法读取 SHA-256")?
        .to_lowercase())
}

fn download(base: &str, name: &str, hash: &str) -> Result<PathBuf> {
    let cache = Path::new(OUT).join("tool-downloads");
    let file = cache.join(name);
    for path in [
        file.clone(),
        Path::new("src-tauri/target/tool-downloads").join(name),
    ] {
        if path.is_file() && digest(&path)? == hash {
            return Ok(path);
        }
    }
    fs::create_dir_all(&cache)?;
    let tmp = tempfile::NamedTempFile::new_in(&cache)?.into_temp_path();
    run(Command::new("curl")
        .args([
            "-fL",
            "--retry",
            "2",
            "--max-time",
            "300",
            "--proto",
            "=https",
            "-o",
        ])
        .arg(&tmp)
        .arg(format!("{base}/{name}")))?;
    if digest(&tmp)? != hash {
        return Err(format!("{name} 的 SHA-256 校验失败").into());
    }
    tmp.persist(&file)?;
    Ok(file)
}

fn windows_icon(exe: &Path, icon: &str) -> Result<()> {
    let original = fs::read(exe)?;
    let mut image = Image::parse(original.as_slice())?;
    let mut resources = image.resource_directory().cloned().unwrap_or_default();
    if resources.get_main_icon()?.is_some() {
        resources.remove_main_icon()?;
    }
    resources.set_main_icon(fs::read(Path::new(ICONS).join(icon))?)?;
    let expected = resources.get_main_icon()?.ok_or("找不到图标")?.to_owned();
    if icon == "icon.ico" {
        image.set_subsystem(IMAGE_SUBSYSTEM_WINDOWS_GUI);
    }
    image.set_resource_directory(resources)?;
    let mut data = image.data().to_owned();
    let mut coff = *image.coff_header();
    // editpe 0.2.4 moves MinGW symbols behind the new resource section but leaves the old offset.
    if coff.pointer_to_symbol_table != 0 {
        let symbols = &original[coff.pointer_to_symbol_table as usize..];
        if !data.ends_with(symbols) {
            return Err("Windows 调试符号不匹配".into());
        }
        coff.pointer_to_symbol_table = (data.len() - symbols.len()).try_into()?;
        let offset = PE_PTR_OFFSET as usize;
        let header = u32::from_le_bytes(data[offset..offset + 4].try_into()?) as usize + 4;
        coff.write_to_prefix(&mut data[header..])
            .map_err(|_| "COFF 头无效")?;
    }
    let check = Image::parse(data.as_slice())?;
    if check.standard_header() != image.standard_header()
        || check
            .resource_directory()
            .ok_or("资源缺失")?
            .get_main_icon()?
            != Some(&expected)
    {
        return Err("Windows 资源校验失败".into());
    }
    fs::write(exe, data)?;
    Ok(())
}

fn prepare(target: &str, work: &Path) -> Result<PathBuf> {
    let tools = work.join("tools");
    fs::create_dir(&tools)?;
    if target == "linux-arm64" {
        // shortcut: upstream has no Linux ARM64 archive, copy host tools until one ships.
        if !cfg!(all(target_os = "linux", target_arch = "aarch64"))
            || output(Command::new("scrcpy").arg("--version"))?
                .split_whitespace()
                .nth(1)
                != Some("5.2")
        {
            return Err("请在安装了 adb 和 scrcpy 5.2 的 Linux ARM64 主机上准备工具".into());
        }
        for tool in ["adb", "scrcpy"] {
            let source = output(Command::new("sh").args(["-c", "command -v \"$1\"", "sh", tool]))?;
            fs::copy(source, tools.join(tool))?;
        }
        fs::copy(
            download(
                BASE,
                "scrcpy-server-v5.2",
                "24c077cb675b72adfa759e9d46a561585201a999fba172e196de85c71aae7e56",
            )?,
            tools.join("scrcpy-server"),
        )?;
        fs::copy(
            download(
                "https://raw.githubusercontent.com/Genymobile/scrcpy/v5.2/app/data",
                "disconnected.png",
                "e394873cd3e2cc3ab0cca6212b10ed2a8a0fad11a05675c8a9fa6f26f3ae12c0",
            )?,
            tools.join("disconnected.png"),
        )?;
    } else {
        let (name, hash) = match target {
            "mac-arm64" => (
                "scrcpy-macos-aarch64-v5.2.tar.gz",
                "d17e8898825532316eb8b15fb1cd2a2c23059d621b1d5ff5918469c7b2ecf454",
            ),
            "mac-x64" => (
                "scrcpy-macos-x86_64-v5.2.tar.gz",
                "52abe47b42f851d0514c123fee6973e7973603a4f9fa61edadc77aac710daecc",
            ),
            "linux-x64" => (
                "scrcpy-linux-x86_64-v5.2.tar.gz",
                "b5a13b73dd82d39dd2816b68e28c2f1ef8944d116b29b21b7f0ffd4cda174a9d",
            ),
            "win" => (
                "scrcpy-win64-v5.2.zip",
                "f5f70ed1f7fa09577f1b6d79743623bfd52f325c5e4d3c37eec6771d8234e0fa",
            ),
            _ => return Err("没有此平台的官方工具".into()),
        };
        let archive = download(BASE, name, hash)?;
        if target == "win" && cfg!(target_os = "linux") {
            run(Command::new("unzip")
                .arg("-q")
                .arg(archive)
                .arg("-d")
                .arg(work))?;
        } else {
            run(Command::new("tar")
                .arg("-xf")
                .arg(archive)
                .arg("-C")
                .arg(work))?;
        }
        let source = work.join(name.trim_end_matches(".tar.gz").trim_end_matches(".zip"));
        for file in fs::read_dir(source)? {
            let file = file?;
            let n = file.file_name().to_string_lossy().to_lowercase();
            if matches!(
                n.as_str(),
                "adb"
                    | "adb.exe"
                    | "scrcpy"
                    | "scrcpy.exe"
                    | "scrcpy-server"
                    | "disconnected.png"
                    | "license"
                    | "license.txt"
            ) || n.ends_with(".dll")
            {
                fs::copy(file.path(), tools.join(file.file_name()))?;
            }
        }
        if target == "win" {
            windows_icon(&tools.join("scrcpy.exe"), "mirror.ico")?;
        }
    }
    fs::copy(
        Path::new(ICONS).join("mirror.png"),
        tools.join("scrcpy.png"),
    )?;
    let ext = if target == "win" { ".exe" } else { "" };
    for bin in ["adb", "scrcpy", "scrcpy-server", "disconnected.png"] {
        let path = tools.join(if matches!(bin, "adb" | "scrcpy") {
            format!("{bin}{ext}")
        } else {
            bin.into()
        });
        if !path.is_file() {
            return Err(format!("缺少 {}", path.display()).into());
        }
    }
    Ok(tools)
}

fn package(
    target: &str,
    triple: &str,
    cross: bool,
    native: bool,
    tools: &Path,
    work: &Path,
) -> Result<PathBuf> {
    let mac = target.starts_with("mac-");
    if mac && !cfg!(target_os = "macos") {
        return Err("请在 macOS 上生成 .app".into());
    }
    let mut cargo = Command::new("cargo");
    if target == "win" && !cfg!(windows) && triple.ends_with("msvc") {
        cargo.arg("xwin");
    }
    let mut build = Path::new(OUT).join("app");
    cargo
        .args([
            "build",
            "--locked",
            "--release",
            "--manifest-path",
            "src-tauri/Cargo.toml",
            "--target-dir",
        ])
        .arg(&build);
    if cross {
        cargo.args(["--target", triple]);
        build.push(triple);
    }
    build.push("release");
    let mut ffmpeg = PathBuf::from("src-tauri/target/mirror-ffmpeg/install");
    if native {
        cargo.args(["--features", "native-mirror", "--bins"]);
        if mac {
            if !fs::read_to_string(ffmpeg.join("build-key"))
                .is_ok_and(|key| key.split_whitespace().nth(1) == Some(triple))
            {
                run(Command::new("bash")
                    .arg("scripts/prepare-mirror-macos.sh")
                    .env("RSCRCPY_TARGET_TRIPLE", triple)
                    .env(
                        "RSCRCPY_MIRROR_BUILD",
                        Path::new(OUT).canonicalize()?.join("mirror-ffmpeg"),
                    ))?;
                ffmpeg = Path::new(OUT).join("mirror-ffmpeg/install");
            }
            cargo.env("FFMPEG_DIR", ffmpeg.canonicalize()?);
        }
    } else {
        cargo.args(["--bin", "rscrcpy"]);
    }
    run(&mut cargo)?;
    let stage = work.join("dist");
    let name = if mac { "Rscrcpy.app" } else { "Rscrcpy" };
    let root = stage.join(name);
    let bin = if mac {
        root.join("Contents/MacOS")
    } else {
        root.clone()
    };
    let resources = if mac {
        root.join("Contents/Resources")
    } else {
        root.clone()
    };
    fs::create_dir_all(&bin)?;
    fs::create_dir_all(&resources)?;
    // Omit only the exact scrcpy license embedded in About.
    for name in ["LICENSE", "LICENSE.txt"] {
        let path = tools.join(name);
        if path.is_file()
            && fs::read_to_string(&path)?
                .lines()
                .eq(include_str!("../licenses/scrcpy.txt").lines())
        {
            fs::remove_file(path)?;
        }
    }
    fs::rename(tools, resources.join("tools"))?;
    let ext = if target == "win" { ".exe" } else { "" };
    let executable = format!("rscrcpy{ext}");
    fs::copy(build.join(&executable), bin.join(&executable))?;
    if target == "win" {
        windows_icon(&bin.join(&executable), "icon.ico")?;
    }
    if native {
        let mirror = format!("rscrcpy-mirror{ext}");
        fs::copy(build.join(&mirror), bin.join(&mirror))?;
        if mac {
            let libs = root.join("Contents/Frameworks");
            fs::create_dir(&libs)?;
            for name in [
                "libavcodec.61.dylib",
                "libavformat.61.dylib",
                "libavutil.59.dylib",
                "libswscale.8.dylib",
            ] {
                fs::copy(ffmpeg.join("lib").join(name), libs.join(name))?;
            }
            let viewer = bin.join(mirror);
            if !output(Command::new("otool").arg("-l").arg(&viewer))?
                .contains("@executable_path/../Frameworks")
            {
                run(Command::new("install_name_tool")
                    .args(["-add_rpath", "@executable_path/../Frameworks"])
                    .arg(&viewer))?;
                run(Command::new("codesign")
                    .args(["--force", "--sign", "-"])
                    .arg(viewer))?;
            }
        }
    }
    if mac {
        fs::copy(
            Path::new(ICONS).join("icon.icns"),
            resources.join("icon.icns"),
        )?;
        let version = output(Command::new("cargo").args([
            "pkgid",
            "--manifest-path",
            "src-tauri/Cargo.toml",
        ]))?;
        let version = version.rsplit(['@', '#']).next().unwrap();
        fs::write(
            root.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>rscrcpy</string>
<key>CFBundleName</key><string>Rscrcpy</string>
<key>CFBundleIdentifier</key><string>app.rscrcpy.desktop</string>
<key>CFBundleIconFile</key><string>icon.icns</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>NSHighResolutionCapable</key><true/>
<key>LSMinimumSystemVersion</key><string>13.0</string>
</dict></plist>"#
            ),
        )?;
    } else if target.starts_with("linux") {
        fs::copy(
            Path::new(ICONS).join("icon.png"),
            resources.join("icon.png"),
        )?;
    }
    let extension = if target.starts_with("linux") {
        "tar.gz"
    } else {
        "zip"
    };
    let archive = format!("Rscrcpy-{target}.{extension}");
    if mac {
        run(Command::new("codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&root))?;
        run(Command::new("codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&root))?;
        run(Command::new("ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&root)
            .arg(stage.join(&archive)))?;
    } else if target == "win" && cfg!(target_os = "linux") {
        run(Command::new("zip")
            .current_dir(&stage)
            .args(["-qr", &archive, name]))?;
    } else {
        run(Command::new("tar").current_dir(&stage).args([
            if target == "win" { "-acf" } else { "-czf" },
            &archive,
            name,
        ]))?;
    }
    let sum = digest(&stage.join(&archive))?;
    fs::write(
        stage.join(format!("{archive}.sha256")),
        format!("{sum}  {archive}\n"),
    )?;
    Ok(stage)
}

fn main() -> Result<()> {
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())?;
    fs::create_dir_all(OUT)?;
    let work = tempfile::tempdir_in(OUT)?;
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--self-test"] {
        for (triple, target) in [
            ("aarch64-apple-darwin", "mac-arm64"),
            ("x86_64-apple-darwin", "mac-x64"),
            ("x86_64-pc-windows-msvc", "win"),
            ("x86_64-unknown-linux-gnu", "linux-x64"),
            ("aarch64-unknown-linux-gnu", "linux-arm64"),
        ] {
            assert_eq!(platform(triple)?, target);
        }
        assert!(platform("aarch64-pc-windows-msvc").is_err());
        assert!(platform("x86_64-unknown-freebsd").is_err());
        let tools = prepare("win", work.path())?;
        assert!(fs::read_to_string(tools.join("LICENSE.txt"))?
            .lines()
            .eq(include_str!("../licenses/scrcpy.txt").lines()));
        let old = fs::read(work.path().join("scrcpy-win64-v5.2/scrcpy.exe"))?;
        let new = fs::read(tools.join("scrcpy.exe"))?;
        let before = Image::parse(old.as_slice())?;
        let after = Image::parse(new.as_slice())?;
        assert_eq!(before.standard_header(), after.standard_header());
        assert_eq!(
            &old[before.coff_header().pointer_to_symbol_table as usize..],
            &new[after.coff_header().pointer_to_symbol_table as usize..]
        );
        for section in before.section_table() {
            if section.name().as_deref() != Some(".rsrc") {
                let start = section.pointer_to_raw_data as usize;
                let end = start + section.size_of_raw_data as usize;
                assert_eq!(&old[start..end], &new[start..end]);
            }
        }
        println!("平台映射、官方校验和、Windows 图标、代码与调试符号检查通过。");
        return Ok(());
    }
    let bundle = args.iter().any(|s| s == "--package");
    let native = args.iter().any(|s| s == "--native-mirror");
    if native && !bundle
        || args
            .iter()
            .any(|s| s != "--package" && s != "--native-mirror")
    {
        return Err("用法 cargo run --manifest-path scripts/Cargo.toml -- [--self-test | --package [--native-mirror]]".into());
    }
    let host = output(Command::new("rustc").arg("-vV"))?;
    let host = host
        .lines()
        .find_map(|s| s.strip_prefix("host: "))
        .ok_or("无法确定本机构建目标")?;
    let triple = env::var("RSCRCPY_TARGET_TRIPLE").unwrap_or_else(|_| host.into());
    let target = platform(&triple)?;
    let cross = triple != host;
    let tools = prepare(target, work.path())?;
    let output = Path::new(OUT);
    let (stage, destination) = if bundle {
        (
            package(target, &triple, cross, native, &tools, work.path())?,
            output.join("dist").join(target),
        )
    } else {
        (
            tools,
            if cross {
                output.join(target)
            } else {
                output.to_owned()
            }
            .join("tools"),
        )
    };
    fs::create_dir_all(destination.parent().unwrap())?;
    let backup = destination.with_extension("old");
    if backup.exists() {
        return Err(format!("存在上次未完成的备份，请先检查 {}", backup.display()).into());
    }
    if destination.exists() {
        fs::rename(&destination, &backup)?;
    }
    if let Err(e) = fs::rename(&stage, &destination) {
        if backup.exists() {
            fs::rename(&backup, &destination)?;
        }
        return Err(e.into());
    }
    if backup.exists() {
        fs::remove_dir_all(backup)?;
    }
    println!("已准备 {target} 工具和资源  {}", destination.display());
    Ok(())
}
