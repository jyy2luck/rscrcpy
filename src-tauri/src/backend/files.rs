use super::devices::quote;
use super::*;
use tauri::ipc::Channel;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub modified: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRequest {
    pub serial: String,
    pub action: String,
    pub paths: Vec<String>,
    pub target: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequest {
    pub serial: String,
    pub direction: String,
    pub sources: Vec<String>,
    pub destination: String,
    pub overwrite: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferEvent {
    pub id: String,
    pub status: String,
    pub file: String,
    pub done: u64,
    pub total: u64,
    pub files_done: usize,
    pub files_total: usize,
    pub error: Option<String>,
}

struct TransferFile {
    source: String,
    destination: String,
    size: u64,
    directory: bool,
}

pub(super) fn remote_path(path: &str) -> Result<String> {
    if !path.starts_with('/')
        || path.contains('\0')
        || path.len() > 4096
        || path.split('/').any(|p| p == "..")
    {
        return Err("设备路径必须是绝对路径，且不能包含上级路径跳转。".into());
    }
    let normalized = path
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/");
    Ok(format!("/{normalized}"))
}

fn mutable_path(path: &str) -> Result<String> {
    let path = remote_path(path)?;
    if path == "/" {
        return Err("不能修改设备根目录。".into());
    }
    Ok(path)
}

fn basename(path: &str) -> Result<&str> {
    path.rsplit('/')
        .find(|name| !name.is_empty())
        .ok_or("文件名无效。".into())
}

impl Backend {
    pub fn list_files(&self, serial: &str, path: &str) -> Result<Vec<FileEntry>> {
        let path = remote_path(path)?;
        let path = quote(&path);
        let script = format!("[ -d {path} ] && [ -r {path} ] || exit 1; for f in {path}/.[!.]* {path}/..?* {path}/*; do [ -e \"$f\" ] || [ -L \"$f\" ] || continue; m=$(stat -c '%f %s %Y' -- \"$f\") || exit 1; printf '%s\\000%s\\000' \"$m\" \"$f\"; done");
        let bytes = self.device_output(serial, &script, 30)?;
        parse_entries(&bytes)
    }

    pub fn file_action(&self, request: FileRequest) -> Result<()> {
        if request.paths.is_empty() || request.paths.len() > 1000 {
            return Err("请选择 1–1000 项文件。".into());
        }
        let paths: Vec<_> = request
            .paths
            .iter()
            .map(|p| mutable_path(p))
            .collect::<Result<_>>()?;
        let mut scripts = Vec::new();
        for path in paths {
            let source = quote(&path);
            let script = match request.action.as_str() {
                "delete" => format!("rm -rf -- {source}"),
                "mkdir" => format!("mkdir -- {source}"),
                "create" => format!("(set -C; : > {source})"),
                "rename" | "copy" | "move" => {
                    let target = if request.action == "rename" {
                        mutable_path(request.target.as_deref().ok_or("缺少目标路径")?)?
                    } else {
                        remote_path(request.target.as_deref().ok_or("缺少目标路径")?)?
                    };
                    let target = if request.action == "rename" {
                        target
                    } else {
                        format!("{}/{}", target.trim_end_matches('/'), basename(&path)?)
                    };
                    if target == path || target.starts_with(&format!("{path}/")) {
                        return Err("目标不能是源文件或其子目录。".into());
                    }
                    let target = quote(&target);
                    let operation = if request.action == "copy" {
                        "cp -a"
                    } else {
                        "mv"
                    };
                    format!("if [ -e {target} ] || [ -L {target} ]; then echo '目标已存在，未覆盖' >&2; exit 1; fi; {operation} -- {source} {target}")
                }
                _ => return Err("不支持的文件操作。".into()),
            };
            scripts.push(format!("({script}) || exit $?"));
        }
        self.device_output(&request.serial, &scripts.join("; "), 120)?;
        Ok(())
    }

    pub fn read_text(&self, serial: &str, path: &str) -> Result<String> {
        let path = remote_path(path)?;
        let path = quote(&path);
        let bytes = self.device_output(serial, &format!("[ -f {path} ] && [ \"$(stat -c %s -- {path})\" -le 1048576 ] || {{ echo '仅支持不超过 1 MiB 的普通文本文件' >&2; exit 1; }}; cat -- {path}"), 20)?;
        if bytes.len() > 1024 * 1024 || bytes.contains(&0) {
            return Err("此文件不是可编辑的小型文本文件。".into());
        }
        String::from_utf8(bytes).map_err(|_| "仅支持 UTF-8 文本文件。".into())
    }

    pub fn write_text(
        &self,
        serial: &str,
        path: &str,
        content: &str,
        expected: &str,
    ) -> Result<()> {
        if content.len() > 1024 * 1024 || content.contains('\0') {
            return Err("文本内容超过 1 MiB 或包含二进制数据。".into());
        }
        let path = mutable_path(path)?;
        if self.read_text(serial, &path)? != expected {
            return Err("文件已被其他程序修改，请重新打开后编辑。".into());
        }
        let mut local = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        local
            .write_all(content.as_bytes())
            .map_err(|e| e.to_string())?;
        self.upload_file(
            serial,
            local.path(),
            &path,
            true,
            &AtomicBool::new(false),
            |_| {},
        )
    }

    pub fn preview_file(&self, serial: &str, path: &str) -> Result<String> {
        let source = mutable_path(path)?;
        let directory = self
            .config_path
            .parent()
            .ok_or("缓存路径无效")?
            .join("previews");
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let name = Path::new(basename(&source)?)
            .file_name()
            .ok_or("文件名无效")?;
        let path = directory.join(format!(
            "{}-{}",
            self.next_id.fetch_add(1, Ordering::Relaxed),
            name.to_string_lossy()
        ));
        let size = self.device_output(
            serial,
            &format!(
                "[ -f {} ] && stat -c %s -- {}",
                quote(&source),
                quote(&source)
            ),
            10,
        )?;
        let size: u64 = String::from_utf8_lossy(&size)
            .trim()
            .parse()
            .map_err(|_| "无法读取文件大小")?;
        if size > 32 * 1024 * 1024 {
            return Err("预览文件上限为 32 MiB，请下载后打开。".into());
        }
        let ext = Path::new(&source)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if ![
            "png", "jpg", "jpeg", "webp", "gif", "bmp", "pdf", "mp3", "wav", "ogg", "mp4", "webm",
            "txt", "json", "log", "csv",
        ]
        .contains(&ext.as_str())
        {
            return Err("此格式请下载后打开。".into());
        }
        self.download_file(
            serial,
            &source,
            &path,
            false,
            &AtomicBool::new(false),
            |_| {},
        )?;
        Ok(display_path(path))
    }

    pub fn start_transfer(
        self: &Arc<Self>,
        request: TransferRequest,
        channel: Channel<TransferEvent>,
    ) -> Result<String> {
        validate_serial(&request.serial)?;
        if !["upload", "download", "install"].contains(&request.direction.as_str())
            || request.sources.is_empty()
            || request.sources.len() > 1000
        {
            return Err("传输请求无效。".into());
        }
        if request.direction == "upload" {
            remote_path(&request.destination)?;
        }
        if request.direction == "download" && !Path::new(&request.destination).is_absolute() {
            return Err("下载目录必须是绝对路径。".into());
        }
        let id = format!(
            "transfer-{}-{}",
            std::process::id(),
            self.next_id.fetch_add(1, Ordering::Relaxed)
        );
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut transfers = self.transfers.lock().map_err(|e| e.to_string())?;
            if transfers.len() >= self.settings()?.concurrency.max(1) as usize {
                return Err("已达到并发任务上限，请等待或取消现有任务。".into());
            }
            transfers.insert(id.clone(), Arc::clone(&cancel));
        }
        let backend = Arc::clone(self);
        let task_id = id.clone();
        thread::spawn(move || {
            let mut event = TransferEvent {
                id: task_id.clone(),
                status: "scanning".into(),
                file: String::new(),
                done: 0,
                total: 0,
                files_done: 0,
                files_total: 0,
                error: None,
            };
            let _ = channel.send(event.clone());
            let result = backend.run_transfer(&request, &cancel, &channel, &mut event);
            event.status = if cancel.load(Ordering::Relaxed) {
                "cancelled"
            } else if result.is_ok() {
                "completed"
            } else {
                "error"
            }
            .into();
            event.error = result.err();
            let _ = channel.send(event);
            if let Ok(mut transfers) = backend.transfers.lock() {
                transfers.remove(&task_id);
            }
        });
        Ok(id)
    }

    pub fn cancel_transfer(&self, id: &str) -> Result<()> {
        if let Some(cancel) = self.transfers.lock().map_err(|e| e.to_string())?.get(id) {
            cancel.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn run_transfer(
        &self,
        request: &TransferRequest,
        cancel: &AtomicBool,
        channel: &Channel<TransferEvent>,
        event: &mut TransferEvent,
    ) -> Result<()> {
        let mut files = Vec::new();
        for source in &request.sources {
            check_cancel(cancel)?;
            if request.direction == "download" {
                let source = mutable_path(source)?;
                let destination = local_child(Path::new(&request.destination), basename(&source)?)?;
                self.scan_download(&request.serial, &source, &destination, &mut files, cancel)?;
            } else {
                let source = Path::new(source);
                if !source.is_absolute() {
                    return Err("请选择本地绝对路径。".into());
                }
                if request.direction == "install" {
                    if !source.is_file()
                        || source
                            .extension()
                            .is_none_or(|e| !e.eq_ignore_ascii_case("apk"))
                    {
                        return Err("请选择有效的 APK 文件。".into());
                    }
                    files.push(TransferFile {
                        source: display_path(source.into()),
                        destination: String::new(),
                        size: fs::metadata(source).map_err(|e| e.to_string())?.len(),
                        directory: false,
                    });
                } else {
                    let name = source
                        .file_name()
                        .and_then(|v| v.to_str())
                        .ok_or("本地文件名无效")?;
                    scan_upload(
                        source,
                        &format!("{}/{}", request.destination.trim_end_matches('/'), name),
                        &mut files,
                        cancel,
                    )?;
                }
            }
        }
        event.total = files.iter().map(|f| f.size).sum();
        event.files_total = files.len();
        event.status = "running".into();
        let _ = channel.send(event.clone());
        for file in files {
            check_cancel(cancel)?;
            event.file = file.source.clone();
            let base = event.done;
            let mut progress = |fraction: u64| {
                event.done = base + fraction.min(file.size);
                let _ = channel.send(event.clone());
            };
            if file.directory {
                if request.direction == "download" {
                    fs::create_dir_all(&file.destination).map_err(|e| e.to_string())?;
                } else {
                    self.device_output(
                        &request.serial,
                        &format!("mkdir -p -- {}", quote(&file.destination)),
                        15,
                    )?;
                }
            } else if request.direction == "upload" {
                self.upload_file(
                    &request.serial,
                    Path::new(&file.source),
                    &file.destination,
                    request.overwrite,
                    cancel,
                    |percentage| progress(file.size.saturating_mul(percentage) / 100),
                )?;
            } else if request.direction == "download" {
                self.download_file(
                    &request.serial,
                    &file.source,
                    Path::new(&file.destination),
                    request.overwrite,
                    cancel,
                    |percentage| progress(file.size.saturating_mul(percentage) / 100),
                )?;
            } else {
                let mut command = self.adb_command()?;
                command.args(["-s", &request.serial, "install", "-r", &file.source]);
                let text = run_transfer_command(&mut command, cancel, |_| {})?;
                if !text.contains("Success") || text.contains("Failure") {
                    return Err(text);
                }
            }
            event.done = base + file.size;
            event.files_done += 1;
            let _ = channel.send(event.clone());
        }
        Ok(())
    }

    fn scan_download(
        &self,
        serial: &str,
        source: &str,
        destination: &Path,
        files: &mut Vec<TransferFile>,
        cancel: &AtomicBool,
    ) -> Result<()> {
        check_cancel(cancel)?;
        if fs::symlink_metadata(destination).is_ok_and(|m| m.is_symlink()) {
            return Err(format!("下载目标包含符号链接：{}", destination.display()));
        }
        if files.len() >= 100_000 {
            return Err("目录超过十万项，请分批传输。".into());
        }
        let parent = source
            .rsplit_once('/')
            .map(|(p, _)| if p.is_empty() { "/" } else { p })
            .ok_or("路径无效")?;
        let entry = self
            .list_files(serial, parent)?
            .into_iter()
            .find(|e| e.path == source)
            .ok_or("源文件不存在或没有访问权限")?;
        if entry.kind == "link" {
            return Err(format!("不自动跟随符号链接：{source}"));
        }
        files.push(TransferFile {
            source: source.into(),
            destination: display_path(destination.into()),
            size: if entry.kind == "directory" {
                0
            } else {
                entry.size
            },
            directory: entry.kind == "directory",
        });
        if entry.kind == "directory" {
            for entry in self.list_files(serial, source)? {
                self.scan_download(
                    serial,
                    &entry.path,
                    &local_child(destination, &entry.name)?,
                    files,
                    cancel,
                )?;
            }
        }
        Ok(())
    }

    fn upload_file(
        &self,
        serial: &str,
        source: &Path,
        target: &str,
        overwrite: bool,
        cancel: &AtomicBool,
        progress: impl FnMut(u64),
    ) -> Result<()> {
        let target = mutable_path(target)?;
        let temporary = format!(
            "{}.rscrcpy-{}-{}",
            target,
            std::process::id(),
            self.next_id.fetch_add(1, Ordering::Relaxed)
        );
        let qtarget = quote(&target);
        let qtemp = quote(&temporary);
        let guard = if overwrite {
            format!("[ ! -d {qtarget} ] || exit 1;")
        } else {
            format!("if [ -e {qtarget} ] || [ -L {qtarget} ]; then echo '目标已存在，未覆盖' >&2; exit 1; fi;")
        };
        self.device_output(serial, &format!("{guard} (set -C; : > {qtemp})"), 15)?;
        let result = (|| {
            let mut command = self.adb_command()?;
            command
                .args(["-s", serial, "push"])
                .arg(source)
                .arg(&temporary);
            run_transfer_command(&mut command, cancel, progress)?;
            check_cancel(cancel)?;
            let guard = if overwrite {
                format!("[ ! -d {qtarget} ] || exit 1;")
            } else {
                format!("if [ -e {qtarget} ] || [ -L {qtarget} ]; then exit 1; fi;")
            };
            self.device_output(serial, &format!("{guard} mv -f -- {qtemp} {qtarget}"), 15)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = self.device_output(serial, &format!("rm -f -- {qtemp}"), 8);
        }
        result
    }

    fn download_file(
        &self,
        serial: &str,
        source: &str,
        target: &Path,
        overwrite: bool,
        cancel: &AtomicBool,
        progress: impl FnMut(u64),
    ) -> Result<()> {
        if !overwrite && target.exists() {
            return Err(format!("目标已存在，未覆盖：{}", target.display()));
        }
        let parent = target.parent().ok_or("下载目录无效")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        let mut command = self.adb_command()?;
        command
            .args(["-s", serial, "pull", source])
            .arg(temporary.path());
        run_transfer_command(&mut command, cancel, progress)?;
        check_cancel(cancel)?;
        temporary.as_file().sync_all().map_err(|e| e.to_string())?;
        if overwrite {
            temporary.persist(target).map_err(|e| e.to_string())?;
        } else {
            temporary
                .persist_noclobber(target)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn local_child(directory: &Path, name: &str) -> Result<PathBuf> {
    let mut components = Path::new(name).components();
    if !matches!(components.next(), Some(std::path::Component::Normal(_)))
        || components.next().is_some()
    {
        return Err("设备文件名不能安全地保存到本机。".into());
    }
    #[cfg(windows)]
    if name.contains(['\\', ':']) || name.ends_with(['.', ' ']) {
        return Err("设备文件名不受 Windows 支持。".into());
    }
    Ok(directory.join(name))
}

fn parse_entries(bytes: &[u8]) -> Result<Vec<FileEntry>> {
    let fields: Vec<_> = bytes.split(|b| *b == 0).collect();
    if fields.last().is_none_or(|v| !v.is_empty()) || fields.len() % 2 == 0 {
        return Err("设备文件列表格式无效。".into());
    }
    let mut entries = Vec::new();
    for pair in fields[..fields.len() - 1].chunks_exact(2) {
        let metadata = std::str::from_utf8(pair[0]).map_err(|e| e.to_string())?;
        let parts: Vec<_> = metadata.split_whitespace().collect();
        if parts.len() != 3 {
            return Err("无法解析设备文件属性。".into());
        }
        let mode = u32::from_str_radix(parts[0], 16).map_err(|e| e.to_string())?;
        let path = remote_path(std::str::from_utf8(pair[1]).map_err(|_| "文件名不是 UTF-8")?)?;
        entries.push(FileEntry {
            name: basename(&path)?.into(),
            path,
            kind: match mode & 0xf000 {
                0x4000 => "directory",
                0xa000 => "link",
                _ => "file",
            }
            .into(),
            size: parts[1].parse().map_err(|_| "文件大小无效")?,
            modified: parts[2].parse().map_err(|_| "文件时间无效")?,
        });
    }
    entries.sort_by_key(|e| (e.kind != "directory", e.name.to_lowercase()));
    Ok(entries)
}

fn scan_upload(
    source: &Path,
    destination: &str,
    files: &mut Vec<TransferFile>,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancel(cancel)?;
    if files.len() >= 100_000 {
        return Err("目录超过十万项，请分批传输。".into());
    }
    let metadata =
        fs::symlink_metadata(source).map_err(|e| format!("{}：{e}", source.display()))?;
    if metadata.is_symlink() || (!metadata.is_dir() && !metadata.is_file()) {
        return Err(format!(
            "不自动传输符号链接或特殊文件：{}",
            source.display()
        ));
    }
    mutable_path(destination)?;
    files.push(TransferFile {
        source: display_path(source.into()),
        destination: destination.into(),
        size: if metadata.is_dir() { 0 } else { metadata.len() },
        directory: metadata.is_dir(),
    });
    if metadata.is_dir() {
        for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "文件名不是 UTF-8")?;
            scan_upload(
                &entry.path(),
                &format!("{destination}/{name}"),
                files,
                cancel,
            )?;
        }
    }
    Ok(())
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err("任务已取消，已完成的文件会保留。".into())
    } else {
        Ok(())
    }
}

fn run_transfer_command(
    command: &mut Command,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let (sender, receiver) = std::sync::mpsc::channel();
    for stream in [
        Box::new(child.stdout.take().ok_or("无法读取传输输出")?) as Box<dyn Read + Send>,
        Box::new(child.stderr.take().ok_or("无法读取传输错误")?),
    ] {
        let sender = sender.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            let mut bytes = Vec::new();
            loop {
                match reader.read_until(b'\r', &mut bytes) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if sender
                            .send(String::from_utf8_lossy(&bytes).into_owned())
                            .is_err()
                        {
                            break;
                        }
                        bytes.clear();
                    }
                }
            }
        });
    }
    drop(sender);
    let started = Instant::now();
    let mut text = String::new();
    let mut stopped = false;
    let status = loop {
        for chunk in receiver.try_iter() {
            collect_progress(&chunk, &mut text, &mut progress);
        }
        if cancel.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(3600) {
            terminate(&mut child)?;
            stopped = true;
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        thread::sleep(Duration::from_millis(40));
    };
    for chunk in receiver {
        collect_progress(&chunk, &mut text, &mut progress);
    }
    check_cancel(cancel)?;
    if stopped {
        return Err("传输超过一小时，已停止。".into());
    }
    if !status.success() {
        return Err(if text.trim().is_empty() {
            format!("传输失败：{status}")
        } else {
            text
        });
    }
    Ok(text)
}

fn collect_progress(chunk: &str, text: &mut String, progress: &mut impl FnMut(u64)) {
    if text.len() > 16 * 1024 {
        text.clear();
    }
    text.push_str(chunk);
    for part in chunk.split('%') {
        let digits: String = part
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if let Ok(value) = digits.parse::<u64>() {
            if value <= 100 {
                progress(value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_null_delimited_names_without_shell_interpretation() {
        let entries = parse_entries(b"81a4 12 123\0/sdcard/a\nb'$(x).txt\0").unwrap();
        assert_eq!(entries[0].name, "a\nb'$(x).txt");
        assert_eq!(entries[0].size, 12);
        assert!(remote_path("/sdcard/../data").is_err());
        assert!(mutable_path("/").is_err());
        assert!(parse_entries(b"bad\0").is_err());
        assert!(local_child(Path::new("/tmp"), "../outside").is_err());
        assert!(local_child(Path::new("/tmp"), "/absolute").is_err());
        assert_eq!(
            local_child(Path::new("/tmp"), "测试.txt").unwrap(),
            Path::new("/tmp/测试.txt")
        );
    }
    #[test]
    fn progress_is_bounded() {
        let mut values = Vec::new();
        collect_progress("[ 42%] file\r[100%] done", &mut String::new(), &mut |n| {
            values.push(n)
        });
        assert_eq!(values, vec![42, 100]);
    }
}
