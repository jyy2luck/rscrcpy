use super::*;
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::sync::mpsc;

mod terminal;
use terminal::read_recording_log;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingRequest {
    pub serial: String,
    pub format: String,
    pub audio: bool,
    pub video_playback: bool,
    pub audio_playback: bool,
    pub orientation: u16,
    pub time_limit: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingInfo {
    pub id: String,
    pub serial: String,
    pub path: String,
    pub status: &'static str,
    pub started_at: u64,
    pub duration_seconds: u64,
    pub bytes: u64,
    pub error: Option<String>,
    pub logs: Vec<String>,
}

impl RecordingInfo {
    fn active(&self) -> bool {
        matches!(self.status, "starting" | "recording" | "stopping")
    }
}

pub(super) struct RecordingSession {
    info: Arc<Mutex<RecordingInfo>>,
    stop: mpsc::Sender<()>,
}

impl Backend {
    pub fn start_recording(&self, request: RecordingRequest) -> Result<RecordingInfo> {
        validate_serial(&request.serial)?;
        let settings = self.effective_settings(&request.serial, None)?;
        validate_settings(&settings)?;
        let mut recordings = self.recordings.lock().map_err(|e| e.to_string())?;
        let active = recordings
            .values()
            .filter_map(|s| s.info.lock().ok())
            .filter(|s| s.active())
            .collect::<Vec<_>>();
        if active.iter().any(|s| s.serial == request.serial) {
            return Err("这台设备已有录屏正在进行。".into());
        }
        if active.len() >= 16 {
            return Err("最多同时录制 16 台设备。".into());
        }
        drop(active);
        let id = format!("recording-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let safe_serial: String = request
            .serial
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let directory = Path::new(&settings.save_dir);
        let path = directory.join(format!(
            "Recording-{safe_serial}-{}-{}.{}",
            timestamp.as_nanos(),
            id,
            request.format
        ));
        let args = recording_args(&request, &settings, &path)?;
        let scrcpy = self
            .find_tool("scrcpy", &settings.scrcpy_path)
            .ok_or("未找到 scrcpy，请检查设置。")?;
        let adb = self
            .find_tool("adb", &settings.adb_path)
            .ok_or("未找到 adb，请检查设置。")?;
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 30,
                cols: 160,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("无法创建录屏控制终端：{e}"))?;
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = Arc::new(Mutex::new(
            pair.master.take_writer().map_err(|e| e.to_string())?,
        ));
        let mut command = CommandBuilder::new(&scrcpy);
        command.args(args);
        for (key, value) in &settings.environment {
            command.env(key, value);
        }
        command.env("ADB", adb);
        if scrcpy.parent() == Some(self.tools_dir.as_path()) {
            command.env("SCRCPY_SERVER_PATH", self.tools_dir.join("scrcpy-server"));
            command.env("SCRCPY_ICON_PATH", self.tools_dir.join("scrcpy.png"));
        }
        fs::create_dir_all(directory).map_err(|e| format!("无法创建录屏保存目录：{e}"))?;
        // Reserve a unique filename before scrcpy opens it; never reuse a previous recording.
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| format!("无法创建录屏文件：{e}"))?;
        let log = Arc::new(Mutex::new(ProcessLog::default()));
        if let Ok(mut log) = log.lock() {
            log.push_line(format!("启动录屏：{}", scrcpy.display()));
        }
        // ConPTY may query the terminal while CreateProcessW is still starting the client.
        let reader_thread = read_recording_log(reader, Arc::clone(&writer), Arc::clone(&log));
        let child = match pair.slave.spawn_command(command) {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_file(&path);
                return Err(format!("无法启动录屏：{error}"));
            }
        };
        drop(pair.slave);
        let info = RecordingInfo {
            id: id.clone(),
            serial: request.serial,
            path: display_path(path),
            status: "starting",
            started_at: timestamp.as_secs(),
            duration_seconds: 0,
            bytes: 0,
            error: None,
            logs: vec![],
        };
        let state = Arc::new(Mutex::new(info.clone()));
        let (stop, control) = mpsc::channel();
        recordings.insert(
            id,
            RecordingSession {
                info: Arc::clone(&state),
                stop,
            },
        );
        // Keep recent results without retaining an unlimited in-memory recording history.
        if recordings.len() > 100 {
            let oldest = recordings
                .iter()
                .filter_map(|(id, s)| {
                    s.info
                        .lock()
                        .ok()
                        .filter(|s| !s.active())
                        .map(|s| (id.clone(), s.started_at))
                })
                .min_by_key(|(_, time)| *time);
            if let Some((id, _)) = oldest {
                recordings.remove(&id);
            }
        }
        thread::spawn(move || {
            supervise_recording(
                child,
                pair.master,
                writer,
                control,
                state,
                log,
                reader_thread,
            )
        });
        Ok(info)
    }

    pub fn list_recordings(&self) -> Result<Vec<RecordingInfo>> {
        let sessions = self.recordings.lock().map_err(|e| e.to_string())?;
        let mut result = sessions
            .values()
            .map(|s| s.info.lock().map(|i| i.clone()).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>>>()?;
        result.sort_by(|a, b| {
            b.started_at
                .cmp(&a.started_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(result)
    }

    pub fn stop_recording(&self, id: &str) -> Result<()> {
        let sessions = self.recordings.lock().map_err(|e| e.to_string())?;
        let session = sessions.get(id).ok_or("录屏记录不存在。")?;
        let mut info = session.info.lock().map_err(|e| e.to_string())?;
        if info.active() && info.status != "stopping" {
            session.stop.send(()).map_err(|_| "录屏控制进程已退出。")?;
            info.status = "stopping";
        }
        Ok(())
    }

    pub fn recording_path(&self, id: &str) -> Result<PathBuf> {
        let sessions = self.recordings.lock().map_err(|e| e.to_string())?;
        let session = sessions.get(id).ok_or("录屏记录不存在。")?;
        let info = session.info.lock().map_err(|e| e.to_string())?;
        if info.active() {
            return Err("正在录屏或保存中，请完成后再打开文件。".into());
        }
        let path = PathBuf::from(&info.path);
        if !path.is_file() {
            return Err("录屏文件不存在。".into());
        }
        Ok(path)
    }

    pub(super) fn finish_recordings(&self, serial: Option<&str>) {
        let sessions = match self.recordings.lock() {
            Ok(sessions) => sessions
                .values()
                .filter(|s| {
                    s.info
                        .lock()
                        .is_ok_and(|i| i.active() && serial.is_none_or(|serial| serial == i.serial))
                })
                .map(|s| (Arc::clone(&s.info), s.stop.clone()))
                .collect::<Vec<_>>(),
            Err(_) => return,
        };
        for (_, stop) in &sessions {
            let _ = stop.send(());
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        while sessions
            .iter()
            .any(|(info, _)| info.lock().is_ok_and(|i| i.active()))
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

pub(super) fn recording_args(
    request: &RecordingRequest,
    settings: &Settings,
    path: &Path,
) -> Result<Vec<String>> {
    if !["mp4", "mkv"].contains(&request.format.as_str())
        || ![0, 90, 180, 270].contains(&request.orientation)
        || request.time_limit > 86400
    {
        return Err(
            "录屏格式应为 MP4／MKV，方向应为 0／90／180／270，时限应为 0–86400 秒。".into(),
        );
    }
    let mut settings = settings.clone();
    settings.audio = request.audio;
    let controlled = |arg: &str| {
        matches!(
            arg.split('=').next().unwrap_or(arg),
            "--record-format"
                | "--record-orientation"
                | "--time-limit"
                | "--no-video-playback"
                | "--no-audio-playback"
                | "--no-playback"
                | "--no-window"
                | "--no-video"
                | "--no-audio"
                | "--video-source"
                | "--window-title"
        )
    };
    settings.scrcpy_options.retain(|key, _| !controlled(key));
    settings.extra_args.retain(|arg| !controlled(arg));
    // AAC is broadly playable in MP4; an explicitly configured codec is still respected.
    if !settings.scrcpy_options.contains_key("--audio-codec")
        && !settings
            .extra_args
            .iter()
            .any(|a| a.starts_with("--audio-codec="))
    {
        settings
            .scrcpy_options
            .insert("--audio-codec".into(), "aac".into());
    }
    let mut args = mirror_args(&request.serial, &settings);
    args.extend([
        format!("--record={}", path.display()),
        format!("--record-format={}", request.format),
        format!("--record-orientation={}", request.orientation),
    ]);
    if !request.video_playback {
        args.push("--no-window".into());
    }
    if !request.audio_playback {
        args.push("--no-audio-playback".into());
    }
    if request.time_limit > 0 {
        args.push(format!("--time-limit={}", request.time_limit));
    }
    args.push("--window-title".into());
    args.push(format!("{} · Rscrcpy 录屏", request.serial));
    Ok(args)
}

fn supervise_recording(
    mut child: Box<dyn portable_pty::Child + Send + Sync>,
    master: Box<dyn portable_pty::MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    control: mpsc::Receiver<()>,
    info: Arc<Mutex<RecordingInfo>>,
    log: Arc<Mutex<ProcessLog>>,
    reader: thread::JoinHandle<()>,
) {
    let mut stopped_at = None;
    let mut recording_at = None;
    let mut failure = None;
    let exit = loop {
        match child.try_wait() {
            Ok(Some(exit)) => break Some(exit),
            Err(error) => {
                failure = Some(format!("读取录屏进程状态失败：{error}"));
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => {}
        }
        if stopped_at.is_none() && control.try_recv().is_ok() {
            if let Err(error) = interrupt_recording(child.as_ref(), &writer) {
                failure = Some(format!("无法发送停止请求：{error}"));
            }
            stopped_at = Some(Instant::now());
        }
        if stopped_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(10)) {
            let _ = child.kill();
            let _ = child.wait();
            failure = Some("录屏未能正常结束，已强制停止；文件可能不完整。".into());
            break None;
        }
        if let (Ok(log), Ok(mut state)) = (log.lock(), info.lock()) {
            if log.recording_started && recording_at.is_none() {
                recording_at = Some(Instant::now());
                state.started_at = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(state.started_at, |time| time.as_secs());
            }
            state.status = if stopped_at.is_some() || state.status == "stopping" {
                "stopping"
            } else if recording_at.is_some() {
                "recording"
            } else {
                "starting"
            };
            state.duration_seconds = recording_at.map_or(0, |at| at.elapsed().as_secs());
            state.bytes = fs::metadata(&state.path).map_or(0, |m| m.len());
            state.logs = log.lines.iter().cloned().collect();
        }
        thread::sleep(Duration::from_millis(100));
    };
    // Close ConPTY while the reader is still draining, so its final output reaches EOF.
    drop(master);
    drop(writer);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !reader.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    if let (Ok(log), Ok(mut state)) = (log.lock(), info.lock()) {
        state.bytes = fs::metadata(&state.path).map_or(0, |m| m.len());
        state.duration_seconds = recording_at.map_or(0, |at| at.elapsed().as_secs());
        state.logs = log.lines.iter().cloned().collect();
        let diagnostic = format!(
            "录屏进程退出：{}；视频文件：{} 字节",
            exit.as_ref()
                .map_or_else(|| "未正常退出".into(), |exit| exit.exit_code().to_string()),
            state.bytes
        );
        state.logs.push(diagnostic);
        let valid = failure.is_none()
            // On Windows Ctrl-C may close the ADB client before scrcpy's quit event.
            && exit.is_some_and(|e| e.success() || stopped_at.is_some())
            && log.recording_complete
            && !log.recording_failed
            && state.bytes > 0;
        state.status = if valid { "completed" } else { "error" };
        state.error = if valid {
            None
        } else {
            Some(failure.unwrap_or_else(|| {
                format!(
                    "录屏未正常完成，已保留现有文件。{}",
                    log.lines
                        .iter()
                        .rev()
                        .take(5)
                        .cloned()
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            }))
        };
    }
}

fn interrupt_recording(
    child: &dyn portable_pty::Child,
    writer: &Mutex<Box<dyn Write + Send>>,
) -> Result<()> {
    #[cfg(unix)]
    {
        let _ = writer;
        // Signal only scrcpy: a terminal Ctrl-C also interrupts its ADB client.
        let pid = child.process_id().ok_or("无法读取录屏进程 ID。")?;
        let status = Command::new("/bin/kill")
            .args(["-INT", &pid.to_string()])
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("无法中断录屏进程。".into());
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        let _ = child;
        // ConPTY delivers Ctrl-C to scrcpy's Windows console handler.
        let mut writer = writer.lock().map_err(|e| e.to_string())?;
        writer
            .write_all(b"\x03")
            .and_then(|()| writer.flush())
            .map_err(|e| e.to_string())
    }
}
