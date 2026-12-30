use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    env,
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) type Result<T> = std::result::Result<T, String>;

/// Small transport boundary for background events. The UI layer supplies the
/// concrete sink, so backend workers do not depend on a window framework.
pub(crate) trait EventSink<T>: Send + Sync + 'static {
    fn send(&self, event: T) -> Result<()>;
}

impl<T, F> EventSink<T> for F
where
    F: Fn(T) -> Result<()> + Send + Sync + 'static,
{
    fn send(&self, event: T) -> Result<()> {
        self(event)
    }
}

mod config;
mod devices;
mod files;
mod recording;
mod terminal;
pub use config::{Configuration, Profile};
pub use devices::{AndroidApp, DeviceDetails, LaunchRequest};
pub use files::{FileEntry, FileRequest, TransferEvent, TransferRequest};
pub use recording::{RecordingInfo, RecordingRequest};
pub use terminal::TerminalEvent;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub adb_path: String,
    pub scrcpy_path: String,
    pub save_dir: String,
    pub max_size: u16,
    pub max_fps: u16,
    pub bitrate_mbps: u16,
    pub native_mirror: bool,
    pub audio: bool,
    pub stay_awake: bool,
    pub show_touches: bool,
    pub auto_connect: bool,
    pub auto_mirror: bool,
    pub float_control: bool,
    #[serde(default = "default_concurrency")]
    pub concurrency: u8,
    pub scrcpy_options: BTreeMap<String, Value>,
    pub extra_args: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

fn default_concurrency() -> u8 {
    5
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub serial: String,
    pub status: String,
    pub model: String,
    pub connection: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub physical_serial: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub settings: Settings,
    pub tools: Tools,
    pub native_mirror_available: bool,
    pub config_path: String,
    pub version: &'static str,
    pub config: Configuration,
}

#[derive(Serialize)]
pub struct Tools {
    pub adb: Option<String>,
    pub scrcpy: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub serial: String,
    pub pid: u32,
    pub status: &'static str,
    pub logs: Vec<String>,
}

#[derive(Default)]
struct ProcessLog {
    lines: VecDeque<String>,
    native_mirror: bool,
    ready: bool,
    recording_started: bool,
    recording_complete: bool,
    recording_failed: bool,
}

impl ProcessLog {
    fn push_line(&mut self, line: String) {
        self.recording_started |= line.contains("Recording started to ");
        self.recording_complete |= line.contains("Recording complete to ");
        self.recording_failed |= line.contains("Recording failed to ");
        self.ready |= if self.native_mirror {
            line == "RSCRCPY_READY"
        } else {
            // Client stdout is buffered when piped; the server device line arrives promptly.
            line.contains("Renderer:")
                || line.contains("Texture:")
                || line.contains("[server] INFO: Device:")
        };
        self.lines.push_back(line);
        if self.lines.len() > 150 {
            self.lines.pop_front();
        }
    }
}

struct Session {
    serial: String,
    child: Child,
    log: Arc<Mutex<ProcessLog>>,
    stopped: bool,
}

impl Session {
    fn stop(&mut self) -> Result<()> {
        if self.child.stdin.take().is_some() {
            let deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < deadline {
                if self.child.try_wait().map_err(|e| e.to_string())?.is_some() {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        terminate(&mut self.child)
    }
}

pub struct Backend {
    config_path: PathBuf,
    tools_dir: PathBuf,
    config: Mutex<Configuration>,
    sessions: Mutex<HashMap<String, Session>>,
    recordings: Mutex<HashMap<String, recording::RecordingSession>>,
    terminals: Mutex<HashMap<String, terminal::TerminalSession>>,
    transfers: Mutex<HashMap<String, Arc<AtomicBool>>>,
    next_id: AtomicU64,
    default_save_dir: PathBuf,
}

impl Backend {
    pub fn new(config_dir: PathBuf, tools_dir: PathBuf, save_dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&config_dir).map_err(|e| format!("无法创建配置目录：{e}"))?;
        let config_path = config_dir.join("settings.json");
        let config = if config_path.exists() {
            let contents = fs::read(&config_path).map_err(|e| format!("无法读取配置：{e}"))?;
            serde_json::from_slice(&contents).map_err(|e| {
                format!(
                    "配置文件无效，原文件已保留（{}）：{e}",
                    config_path.display()
                )
            })?
        } else {
            Configuration {
                settings: Settings {
                    save_dir: save_dir.to_string_lossy().into_owned(),
                    max_size: 1920,
                    max_fps: 60,
                    bitrate_mbps: 8,
                    audio: true,
                    concurrency: 5,
                    ..Settings::default()
                },
                ..Configuration::default()
            }
        };
        Ok(Self {
            config_path,
            tools_dir,
            config: Mutex::new(config),
            sessions: Mutex::new(HashMap::new()),
            recordings: Mutex::new(HashMap::new()),
            terminals: Mutex::new(HashMap::new()),
            transfers: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            default_save_dir: save_dir,
        })
    }

    fn settings(&self) -> Result<Settings> {
        self.config
            .lock()
            .map(|value| value.settings.clone())
            .map_err(|e| e.to_string())
    }

    pub fn bootstrap(&self) -> Result<Bootstrap> {
        let settings = self.settings()?;
        Ok(Bootstrap {
            tools: Tools {
                adb: self.find_tool("adb", &settings.adb_path).map(display_path),
                scrcpy: self
                    .find_tool("scrcpy", &settings.scrcpy_path)
                    .map(display_path),
            },
            native_mirror_available: self.native_mirror_path().is_some(),
            settings,
            config_path: self.config_path.to_string_lossy().into_owned(),
            version: env!("CARGO_PKG_VERSION"),
            config: self.configuration()?,
        })
    }

    pub fn save_settings(&self, settings: Settings) -> Result<Bootstrap> {
        validate_settings(&settings)?;
        self.update_config(|config| {
            config.settings = settings;
            Ok(())
        })?;
        self.bootstrap()
    }

    fn find_tool(&self, name: &str, configured: &str) -> Option<PathBuf> {
        if !configured.is_empty() {
            return Path::new(configured)
                .is_file()
                .then(|| PathBuf::from(configured));
        }
        let executable = format!("{name}{}", env::consts::EXE_SUFFIX);
        let bundled = self.tools_dir.join(&executable);
        if bundled.is_file() {
            return Some(bundled);
        }
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .map(|dir| dir.join(&executable))
            .find(|path| path.is_file())
    }

    fn bundled_server(&self, scrcpy: &Path) -> Option<PathBuf> {
        // System installs can keep the server under share/scrcpy instead of bin.
        let server = self.tools_dir.join("scrcpy-server");
        (scrcpy.parent() == Some(self.tools_dir.as_path()) && server.is_file()).then_some(server)
    }

    fn adb_command(&self) -> Result<Command> {
        let settings = self.settings()?;
        let adb = self
            .find_tool("adb", &settings.adb_path)
            .ok_or("未找到 adb，请在设置中选择 adb 可执行文件。")?;
        let mut command = tool_command(&adb);
        command.envs(&settings.environment);
        Ok(command)
    }

    pub fn list_devices(&self) -> Result<Vec<Device>> {
        let mut command = self.adb_command()?;
        command.args(["devices", "-l"]);
        let output = run_output(&mut command, Duration::from_secs(8))?;
        let current = parse_devices(&String::from_utf8_lossy(&output));
        self.remember_devices(current)
    }

    pub fn connect(&self, host: &str, port: u16) -> Result<String> {
        let endpoint = endpoint(host, port)?;
        let mut command = self.adb_command()?;
        command.args(["connect", &endpoint]);
        let output = run_output(&mut command, Duration::from_secs(12))?;
        let message = String::from_utf8_lossy(&output).trim().to_owned();
        let lower = message.to_lowercase();
        if ["failed", "cannot connect", "unable to connect", "error:"]
            .iter()
            .any(|s| lower.contains(s))
        {
            return Err(message);
        }
        Ok(message)
    }

    pub fn pair(&self, host: &str, port: u16, code: &str) -> Result<String> {
        let endpoint = endpoint(host, port)?;
        if code.len() != 6 || !code.bytes().all(|c| c.is_ascii_digit()) {
            return Err("配对码必须是 6 位数字。".into());
        }
        let mut command = self.adb_command()?;
        command.args(["pair", &endpoint, code]);
        let output = run_output(&mut command, Duration::from_secs(20))?;
        let message = String::from_utf8_lossy(&output).trim().to_owned();
        if !message.to_lowercase().contains("successfully paired") {
            return Err(if message.is_empty() {
                "配对失败，请检查端口和配对码。".into()
            } else {
                message
            });
        }
        Ok(message)
    }

    pub fn disconnect(&self, serial: &str) -> Result<()> {
        validate_serial(serial)?;
        if !serial.contains(':') && !serial.starts_with("adb-") {
            return Err("USB 设备请直接拔出连接线。".into());
        }
        self.finish_recordings(Some(serial));
        for session in self.sessions()?.iter().filter(|s| s.serial == serial) {
            self.stop_mirror(&session.id)?;
        }
        let mut command = self.adb_command()?;
        command.args(["disconnect", serial]);
        run_output(&mut command, Duration::from_secs(8))?;
        Ok(())
    }

    pub fn start_mirror(&self, serial: &str) -> Result<()> {
        validate_serial(serial)?;
        let settings = self.effective_settings(serial, None)?;
        validate_settings(&settings)?;
        if settings.native_mirror && !serial.contains(':') && !serial.starts_with("adb-") {
            if let Some(executable) = self.native_mirror_path() {
                return self.spawn_native_mirror(serial, &executable, &settings);
            }
        }
        self.spawn_session(serial, serial, mirror_args(serial, &settings), &settings)
    }

    fn native_mirror_path(&self) -> Option<PathBuf> {
        if !cfg!(feature = "native-mirror") {
            return None;
        }
        let path = env::current_exe()
            .ok()?
            .with_file_name(format!("rscrcpy-mirror{}", env::consts::EXE_SUFFIX));
        path.is_file().then_some(path)
    }

    fn spawn_native_mirror(
        &self,
        serial: &str,
        executable: &Path,
        settings: &Settings,
    ) -> Result<()> {
        let adb = self
            .find_tool("adb", &settings.adb_path)
            .ok_or("未找到 adb，请检查设置。")?;
        let server = self.tools_dir.join("scrcpy-server");
        if !server.is_file() {
            return Err("缺少 Rust 投屏所需的 scrcpy-server。".into());
        }
        let mut command = tool_command(executable);
        command.arg(adb).arg(serial).arg(server).args([
            settings.max_size.to_string(),
            settings.max_fps.to_string(),
            settings.bitrate_mbps.to_string(),
        ]);
        command.envs(&settings.environment);
        self.spawn_mirror_process(serial, serial, command, true)
    }

    fn spawn_session(
        &self,
        key: &str,
        serial: &str,
        args: Vec<String>,
        settings: &Settings,
    ) -> Result<()> {
        let scrcpy = self
            .find_tool("scrcpy", &settings.scrcpy_path)
            .ok_or("未找到 scrcpy，请检查设置。")?;
        let adb = self
            .find_tool("adb", &settings.adb_path)
            .ok_or("未找到 adb，请检查设置。")?;
        let mut command = tool_command(&scrcpy);
        command.args(args);
        command.envs(&settings.environment);
        command.env("ADB", adb);
        command.env("SCRCPY_ICON_DIR", &self.tools_dir);
        if let Some(server) = self.bundled_server(&scrcpy) {
            command.env("SCRCPY_SERVER_PATH", server);
        }
        self.spawn_mirror_process(key, serial, command, false)
    }

    fn spawn_mirror_process(
        &self,
        key: &str,
        serial: &str,
        mut command: Command,
        native_mirror: bool,
    ) -> Result<()> {
        let mut sessions = self.sessions.lock().map_err(|e| e.to_string())?;
        if let Some(session) = sessions.get_mut(key) {
            if session
                .child
                .try_wait()
                .map_err(|e| e.to_string())?
                .is_none()
            {
                return Err("此设备已经在投屏。".into());
            }
        }
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command.stdin(if native_mirror {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut child = command
            .spawn()
            .map_err(|e| format!("无法启动投屏进程：{e}"))?;
        let log = Arc::new(Mutex::new(ProcessLog {
            native_mirror,
            ..ProcessLog::default()
        }));
        if let Some(stdout) = child.stdout.take() {
            read_log(stdout, Arc::clone(&log));
        }
        if let Some(stderr) = child.stderr.take() {
            read_log(stderr, Arc::clone(&log));
        }
        sessions.insert(
            key.to_owned(),
            Session {
                serial: serial.to_owned(),
                child,
                log,
                stopped: false,
            },
        );
        Ok(())
    }

    pub fn sessions(&self) -> Result<Vec<SessionInfo>> {
        let mut sessions = self.sessions.lock().map_err(|e| e.to_string())?;
        let mut result = Vec::new();
        for (id, session) in sessions.iter_mut() {
            let exit = session.child.try_wait().map_err(|e| e.to_string())?;
            let log = session.log.lock().map_err(|e| e.to_string())?;
            let status = if session.stopped {
                "stopped"
            } else if let Some(exit) = exit {
                if exit.success() {
                    "closed"
                } else {
                    "error"
                }
            } else if log.ready {
                "running"
            } else {
                "starting"
            };
            result.push(SessionInfo {
                id: id.clone(),
                serial: session.serial.clone(),
                pid: session.child.id(),
                status,
                logs: log.lines.iter().cloned().collect(),
            });
        }
        result.sort_by(|a, b| a.serial.cmp(&b.serial));
        Ok(result)
    }

    pub fn stop_mirror(&self, serial: &str) -> Result<()> {
        let mut sessions = self.sessions.lock().map_err(|e| e.to_string())?;
        if let Some(session) = sessions.get_mut(serial) {
            session.stop()?;
            session.stopped = true;
        }
        Ok(())
    }

    pub fn screenshot(&self, serial: &str) -> Result<String> {
        validate_serial(serial)?;
        let settings = self.effective_settings(serial, None)?;
        validate_settings(&settings)?;
        let mut command = self.adb_command()?;
        command.args(["-s", serial, "exec-out", "screencap", "-p"]);
        let png = run_output(&mut command, Duration::from_secs(20))?;
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("设备未返回有效的 PNG 截图。".into());
        }
        let directory = Path::new(&settings.save_dir);
        fs::create_dir_all(directory).map_err(|e| format!("无法创建截图目录：{e}"))?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let serial: String = serial
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = directory.join(format!("Screenshot-{serial}-{timestamp}.png"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| format!("无法保存截图：{e}"))?;
        if let Err(error) = file.write_all(&png).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(format!("截图写入失败：{error}"));
        }
        Ok(display_path(path))
    }

    pub fn output_dir(&self, serial: Option<&str>) -> Result<PathBuf> {
        let settings = match serial {
            Some(serial) => self.effective_settings(serial, None)?,
            None => self.settings()?,
        };
        validate_settings(&settings)?;
        let path = PathBuf::from(settings.save_dir);
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn shutdown(&self) {
        self.finish_recordings(None);
        if let Ok(transfers) = self.transfers.lock() {
            for cancel in transfers.values() {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        if let Ok(mut terminals) = self.terminals.lock() {
            for session in terminals.values_mut() {
                let _ = session.stop();
            }
            terminals.clear();
        }
        if let Ok(mut sessions) = self.sessions.lock() {
            for session in sessions.values_mut() {
                if let Err(error) = session.stop() {
                    eprintln!("关闭投屏进程失败：{error}");
                }
            }
        }
    }
}

fn display_path(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

pub(crate) fn validate_serial(serial: &str) -> Result<()> {
    if serial.is_empty()
        || serial.len() > 256
        || serial.chars().any(char::is_whitespace)
        || serial.chars().any(char::is_control)
    {
        return Err("设备序列号无效。".into());
    }
    Ok(())
}

fn validate_settings(settings: &Settings) -> Result<()> {
    config::validate_options(settings)?;
    for path in [&settings.adb_path, &settings.scrcpy_path] {
        if !path.is_empty() && (!Path::new(path).is_absolute() || !Path::new(path).is_file()) {
            return Err(format!("请选择有效的可执行文件绝对路径：{path}"));
        }
    }
    if !Path::new(&settings.save_dir).is_absolute() {
        return Err("截图目录必须是绝对路径。".into());
    }
    if settings.max_size > 8192
        || settings.max_fps > 240
        || !(1..=100).contains(&settings.bitrate_mbps)
    {
        return Err("投屏参数超出范围：分辨率 0–8192、帧率 0–240、码率 1–100 Mbps。".into());
    }
    Ok(())
}

fn endpoint(host: &str, port: u16) -> Result<String> {
    let host = host.trim();
    if port == 0 || host.is_empty() || host.len() > 253 {
        return Err("请输入有效的主机和端口。".into());
    }
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return Ok(match ip {
            IpAddr::V4(_) => format!("{ip}:{port}"),
            IpAddr::V6(_) => format!("[{ip}]:{port}"),
        });
    }
    if !host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    }) {
        return Err("主机应为 IP 地址或有效的主机名，请单独填写端口。".into());
    }
    Ok(format!("{host}:{port}"))
}

fn parse_devices(text: &str) -> Vec<Device> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            if line.starts_with("List of devices") || serial.starts_with('*') {
                return None;
            }
            let status = parts.next()?;
            if !matches!(
                status,
                "device"
                    | "unauthorized"
                    | "offline"
                    | "recovery"
                    | "sideload"
                    | "bootloader"
                    | "no"
            ) {
                return None;
            }
            let model = parts
                .find_map(|part| part.strip_prefix("model:"))
                .unwrap_or(serial)
                .replace('_', " ");
            Some(Device {
                serial: serial.to_owned(),
                status: if status == "no" {
                    "no-permissions"
                } else {
                    status
                }
                .to_owned(),
                remark: String::new(),
                physical_serial: String::new(),
                model,
                connection: if serial.contains(':') || serial.starts_with("adb-") {
                    "wireless"
                } else {
                    "usb"
                }
                .to_owned(),
            })
        })
        .collect()
}

fn mirror_args(serial: &str, settings: &Settings) -> Vec<String> {
    let mut args = vec![
        "--serial".into(),
        serial.into(),
        "--window-title".into(),
        format!("{serial} · Rscrcpy"),
    ];
    if settings.max_size > 0 {
        args.push(format!("--max-size={}", settings.max_size));
    }
    if settings.max_fps > 0 {
        args.push(format!("--max-fps={}", settings.max_fps));
    }
    args.push(format!("--video-bit-rate={}M", settings.bitrate_mbps));
    if !settings.audio {
        args.push("--no-audio".into());
    }
    if settings.stay_awake {
        args.push("--stay-awake".into());
    }
    if settings.show_touches {
        args.push("--show-touches".into());
    }
    for (key, value) in &settings.scrcpy_options {
        if key.starts_with("--camera-")
            || key.starts_with("--record-")
            || [
                "--time-limit",
                "--no-video-playback",
                "--no-audio-playback",
                "--new-display",
                "--display-ime-policy",
                "--flex-display",
                "--no-vd-destroy-content",
            ]
            .contains(&key.as_str())
        {
            continue;
        }
        match value {
            Value::Bool(true) => args.push(key.clone()),
            Value::Bool(false) | Value::Null => {}
            Value::String(text) if text.is_empty() => {}
            Value::String(text) => args.push(format!("{key}={text}")),
            value => args.push(format!("{key}={value}")),
        }
    }
    args.extend(settings.extra_args.clone());
    args
}

fn tool_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

fn run_output(command: &mut Command, timeout: Duration) -> Result<Vec<u8>> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("无法执行工具：{e}"))?;
    let stdout = child.stdout.take().ok_or("无法读取工具输出。")?;
    let stderr = child.stderr.take().ok_or("无法读取工具错误。")?;
    let read = |stream: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            stream
                .take(64 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() > 64 * 1024 * 1024 {
                return Err("工具输出超过 64 MiB。".into());
            }
            Ok::<_, String>(bytes)
        })
    };
    let stdout = read(Box::new(stdout));
    let stderr = read(Box::new(stderr));
    let started = Instant::now();
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = terminate(&mut child);
                break Err("操作超时，请检查设备连接和 USB 调试授权。".to_owned());
            }
            Err(error) => {
                let _ = terminate(&mut child);
                break Err(error.to_string());
            }
        }
    };
    let stdout = stdout.join().map_err(|_| "读取工具输出失败。")?;
    let stderr = stderr.join().map_err(|_| "读取工具错误失败。")?;
    let status = result?;
    let stdout = stdout?;
    let stderr = stderr?;
    if !status.success() {
        let error = format!(
            "{}\n{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        );
        return Err(if error.trim().is_empty() {
            format!("工具异常退出：{status}")
        } else {
            error.trim().chars().take(4096).collect()
        });
    }
    Ok(stdout)
}

fn read_log(
    stream: impl Read + Send + 'static,
    log: Arc<Mutex<ProcessLog>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else {
                break;
            };
            if let Ok(mut log) = log.lock() {
                log.push_line(line);
            }
        }
    })
}

fn terminate(child: &mut Child) -> Result<()> {
    if child.try_wait().map_err(|e| e.to_string())?.is_some() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        // The process has its own group; do not touch the shared ADB server.
        let _ = Command::new("kill")
            .args(["-TERM", "--", &format!("-{}", child.id())])
            .status();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .status();
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(0x08000000)
            .status();
    }
    if child.try_wait().map_err(|e| e.to_string())?.is_none() {
        child.kill().map_err(|e| e.to_string())?;
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
