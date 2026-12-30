mod backend;

use backend::{
    AndroidApp, Backend, Device, FileEntry, RecordingInfo, RecordingRequest, SessionInfo, Settings,
    TerminalEvent,
};
use cpui::{App, Appearance, Bitmap, Color, IconName, Options, Theme, Tone, Ui};
use std::{
    env,
    path::PathBuf,
    process::Command,
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;

enum UiEvent {
    Devices(Result<Vec<Device>>),
    Apps(Result<Vec<AndroidApp>>),
    Files(Result<Vec<FileEntry>>),
    Recordings(Result<Vec<RecordingInfo>>),
    Sessions(Result<Vec<SessionInfo>>),
    Operation(Result<String>),
    Terminal(Result<(String, TerminalEvent)>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Devices,
    Apps,
    Files,
    Terminal,
    Settings,
    Tasks,
}

fn app_data_dir() -> PathBuf {
    if cfg!(windows) {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| env::current_dir().unwrap_or_default())
            .join("Rscrcpy")
    } else if cfg!(target_os = "macos") {
        env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| env::current_dir().unwrap_or_default())
            .join("Library/Application Support/Rscrcpy")
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| env::current_dir().unwrap_or_default())
            .join("rscrcpy")
    }
}

fn tools_dir() -> PathBuf {
    let candidates = env::current_exe()
        .ok()
        .map(|exe| {
            let parent = exe.parent().unwrap_or_else(|| std::path::Path::new("."));
            vec![
                parent.join("tools"),
                parent.join("../Resources/tools"),
                parent.join("../../resources/tools"),
            ]
        })
        .unwrap_or_default();
    candidates
        .into_iter()
        .find(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from("tools"))
}

fn open_path(path: &str) -> Result<()> {
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg(path).status()
    } else if cfg!(windows) {
        Command::new("cmd").args(["/C", "start", "", path]).status()
    } else {
        Command::new("xdg-open").arg(path).status()
    }
    .map_err(|error| error.to_string())?;
    result
        .success()
        .then_some(())
        .ok_or_else(|| "系统无法打开此路径。".into())
}

struct NativeApp {
    backend: Arc<Backend>,
    devices: Vec<Device>,
    apps: Vec<AndroidApp>,
    files: Vec<FileEntry>,
    recordings: Vec<RecordingInfo>,
    sessions: Vec<SessionInfo>,
    settings: Settings,
    config_path: String,
    page: Page,
    selected: Option<String>,
    error: Option<String>,
    notice: Option<String>,
    refreshing: bool,
    busy: bool,
    requested_initial_refresh: bool,
    last_refresh: Instant,
    results: mpsc::Receiver<UiEvent>,
    sender: mpsc::Sender<UiEvent>,
    app_search: String,
    file_search: String,
    file_path: String,
    host: String,
    port: u16,
    pairing_port: u16,
    pair_code: String,
    terminal_id: Option<String>,
    terminal_output: String,
    terminal_input: String,
    terminal_exited: bool,
}

impl NativeApp {
    fn new(backend: Arc<Backend>) -> Result<Self> {
        let bootstrap = backend.bootstrap()?;
        let (sender, results) = mpsc::channel();
        Ok(Self {
            backend,
            devices: Vec::new(),
            apps: Vec::new(),
            files: Vec::new(),
            recordings: Vec::new(),
            sessions: Vec::new(),
            settings: bootstrap.settings,
            config_path: bootstrap.config_path,
            page: Page::Devices,
            selected: None,
            error: None,
            notice: None,
            refreshing: false,
            busy: false,
            requested_initial_refresh: false,
            last_refresh: Instant::now() - Duration::from_secs(4),
            results,
            sender,
            app_search: String::new(),
            file_search: String::new(),
            file_path: "/sdcard".into(),
            host: String::new(),
            port: 5555,
            pairing_port: 37000,
            pair_code: String::new(),
            terminal_id: None,
            terminal_output: String::new(),
            terminal_input: String::new(),
            terminal_exited: false,
        })
    }

    fn selected_serial(&self) -> Option<String> {
        self.selected.clone().or_else(|| {
            self.devices
                .iter()
                .find(|device| device.status == "device")
                .map(|device| device.serial.clone())
        })
    }

    fn refresh(&mut self, ui: &Ui<'_>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.last_refresh = Instant::now();
        let backend = Arc::clone(&self.backend);
        let sender = self.sender.clone();
        let waker = ui.waker();
        thread::spawn(move || {
            let devices = backend.list_devices();
            let recordings = backend.list_recordings();
            let sessions = backend.sessions();
            let _ = sender.send(UiEvent::Devices(devices));
            let _ = sender.send(UiEvent::Recordings(recordings));
            let _ = sender.send(UiEvent::Sessions(sessions));
            waker.wake();
        });
    }

    fn load_apps(&mut self, ui: &Ui<'_>) {
        let Some(serial) = self.selected_serial() else {
            return;
        };
        let sender = self.sender.clone();
        let backend = Arc::clone(&self.backend);
        let waker = ui.waker();
        self.busy = true;
        thread::spawn(move || {
            let _ = sender.send(UiEvent::Apps(backend.list_apps(&serial)));
            waker.wake();
        });
    }

    fn load_files(&mut self, ui: &Ui<'_>) {
        let Some(serial) = self.selected_serial() else {
            return;
        };
        let path = self.file_path.clone();
        let sender = self.sender.clone();
        let backend = Arc::clone(&self.backend);
        let waker = ui.waker();
        self.busy = true;
        thread::spawn(move || {
            let _ = sender.send(UiEvent::Files(backend.list_files(&serial, &path)));
            waker.wake();
        });
    }

    fn poll(&mut self) {
        while let Ok(event) = self.results.try_recv() {
            match event {
                UiEvent::Devices(result) => {
                    self.refreshing = false;
                    match result {
                        Ok(devices) => {
                            if self.selected.as_ref().is_some_and(|serial| {
                                !devices.iter().any(|device| &device.serial == serial)
                            }) {
                                self.selected = None;
                            }
                            self.devices = devices;
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                UiEvent::Apps(result) => {
                    self.busy = false;
                    match result {
                        Ok(apps) => self.apps = apps,
                        Err(error) => self.error = Some(error),
                    }
                }
                UiEvent::Files(result) => {
                    self.busy = false;
                    match result {
                        Ok(files) => self.files = files,
                        Err(error) => self.error = Some(error),
                    }
                }
                UiEvent::Recordings(result) => {
                    if let Ok(recordings) = result {
                        self.recordings = recordings;
                    }
                }
                UiEvent::Sessions(result) => {
                    if let Ok(sessions) = result {
                        self.sessions = sessions;
                    }
                }
                UiEvent::Operation(result) => {
                    self.busy = false;
                    match result {
                        Ok(message) => {
                            if let Some(id) = message.strip_prefix("终端已打开：") {
                                self.terminal_id = Some(id.to_owned());
                                self.terminal_exited = false;
                                self.busy = false;
                            }
                            self.notice = Some(message);
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                UiEvent::Terminal(result) => match result {
                    Ok((id, TerminalEvent::Data { bytes })) => {
                        if self.terminal_id.as_deref() == Some(id.as_str()) {
                            self.terminal_output
                                .push_str(&String::from_utf8_lossy(&bytes));
                        }
                    }
                    Ok((id, TerminalEvent::Exit { code })) => {
                        if self.terminal_id.as_deref() == Some(id.as_str()) {
                            self.terminal_output
                                .push_str(&format!("\n[终端已退出：{code}]\n"));
                            self.terminal_exited = true;
                        }
                    }
                    Err(error) => self.error = Some(error),
                },
            }
        }
    }

    fn toggle_recording(&mut self, serial: String, ui: &Ui<'_>) {
        let active = self
            .recordings
            .iter()
            .find(|recording| {
                recording.serial == serial
                    && ["starting", "recording", "stopping"].contains(&recording.status)
            })
            .map(|recording| recording.id.clone());
        let settings = self.settings.clone();
        let backend = Arc::clone(&self.backend);
        let sender = self.sender.clone();
        let waker = ui.waker();
        self.busy = true;
        thread::spawn(move || {
            let result = if let Some(id) = active {
                backend.stop_recording(&id).map(|_| "正在保存录屏…".into())
            } else {
                backend
                    .start_recording(RecordingRequest {
                        serial,
                        format: settings
                            .scrcpy_options
                            .get("--record-format")
                            .and_then(|value| value.as_str())
                            .unwrap_or("mp4")
                            .into(),
                        audio: settings.audio,
                        video_playback: true,
                        audio_playback: true,
                        orientation: settings
                            .scrcpy_options
                            .get("--record-orientation")
                            .and_then(|value| value.as_str())
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0),
                        time_limit: settings
                            .scrcpy_options
                            .get("--time-limit")
                            .and_then(|value| value.as_u64())
                            .unwrap_or(0) as u32,
                    })
                    .map(|_| "录屏已开始".into())
            };
            let _ = sender.send(UiEvent::Operation(result));
            waker.wake();
        });
    }

    fn start_mirror(&mut self, serial: String, ui: &Ui<'_>) {
        let backend = Arc::clone(&self.backend);
        let sender = self.sender.clone();
        let waker = ui.waker();
        self.busy = true;
        thread::spawn(move || {
            let result = backend
                .start_mirror(&serial)
                .map(|_| format!("已开始投屏：{serial}"));
            let _ = sender.send(UiEvent::Operation(result));
            waker.wake();
        });
    }

    fn connect(&mut self, pair: bool, ui: &Ui<'_>) {
        let host = self.host.clone();
        let port = if pair { self.pairing_port } else { self.port };
        let code = self.pair_code.clone();
        let backend = Arc::clone(&self.backend);
        let sender = self.sender.clone();
        let waker = ui.waker();
        self.busy = true;
        thread::spawn(move || {
            let result = if pair {
                backend.pair(&host, port, &code)
            } else {
                backend.connect(&host, port)
            };
            let _ = sender.send(UiEvent::Operation(result));
            waker.wake();
        });
    }

    fn open_terminal(&mut self, ui: &Ui<'_>) {
        if self.terminal_id.is_some() {
            return;
        }
        let serial = self.selected_serial();
        let backend = Arc::clone(&self.backend);
        let sender = self.sender.clone();
        let waker = ui.waker();
        self.busy = true;
        thread::spawn(move || {
            let id_slot = Arc::new(std::sync::Mutex::new(None::<String>));
            let pending = Arc::new(std::sync::Mutex::new(Vec::<TerminalEvent>::new()));
            let output_sender = sender.clone();
            let slot = Arc::clone(&id_slot);
            let pending_events = Arc::clone(&pending);
            let result = backend.open_terminal(serial, 100, 30, move |event| {
                let id = slot.lock().map_err(|error| error.to_string())?.clone();
                if let Some(id) = id {
                    output_sender
                        .send(UiEvent::Terminal(Ok((id, event))))
                        .map_err(|error| error.to_string())?;
                } else {
                    pending_events
                        .lock()
                        .map_err(|error| error.to_string())?
                        .push(event);
                }
                Ok(())
            });
            match result {
                Ok(id) => {
                    if let Ok(mut slot) = id_slot.lock() {
                        *slot = Some(id.clone());
                    }
                    if let Ok(mut events) = pending.lock() {
                        for event in events.drain(..) {
                            let _ = sender.send(UiEvent::Terminal(Ok((id.clone(), event))));
                        }
                    }
                    let _ = sender.send(UiEvent::Operation(Ok(format!("终端已打开：{id}"))));
                }
                Err(error) => {
                    let _ = sender.send(UiEvent::Operation(Err(error)));
                }
            }
            waker.wake();
        });
    }

    fn draw_navigation(&mut self, ui: &mut Ui<'_>) {
        const PAGES: [(Page, &str, IconName); 6] = [
            (Page::Devices, "设备", IconName::Monitor),
            (Page::Apps, "应用", IconName::List),
            (Page::Files, "文件", IconName::Folder),
            (Page::Terminal, "终端", IconName::Terminal),
            (Page::Settings, "设置", IconName::Settings),
            (Page::Tasks, "任务", IconName::List),
        ];
        ui.row().w_fill().gap(6).children(|ui| {
            ui.title("Rscrcpy");
            ui.text("Android 工作空间").muted();
            ui.spacer();
            for (page, label, icon) in PAGES {
                let mut button = ui.button(label).icon(icon);
                if self.page == page {
                    button = button.primary();
                }
                if button.clicked() {
                    self.page = page;
                    if page == Page::Apps {
                        self.load_apps(ui);
                    }
                    if page == Page::Files {
                        self.load_files(ui);
                    }
                }
            }
        });
    }

    fn draw_devices(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(12).children(|ui| {
            ui.heading("设备总览");
            ui.text(format_args!("{} 台设备", self.devices.len()))
                .muted();
            ui.spacer();
            if self.refreshing {
                ui.spinner();
            }
            if ui.button("刷新").icon(IconName::Refresh).clicked() {
                self.refresh(ui);
            }
        });
        ui.text("所有连接，尽在一处。选择设备查看详情或开始工作。")
            .muted();
        ui.card().w_fill().p(16).gap(8).children(|ui| {
            if self.devices.is_empty() && !self.refreshing {
                ui.empty("没有发现设备")
                    .description("连接 Android 设备并开启 USB 调试后点击刷新。");
            }
            for device in self.devices.clone() {
                let online = device.status == "device";
                let serial = device.serial.clone();
                ui.key(&serial, |ui| {
                    ui.row().w_fill().gap(10).p(10).children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text(if device.remark.is_empty() {
                                device.model.as_str()
                            } else {
                                device.remark.as_str()
                            });
                            ui.text(format_args!("{} · {}", device.model, device.serial))
                                .muted();
                        });
                        ui.spacer();
                        ui.badge(if online {
                            "已连接"
                        } else if device.status == "unauthorized" {
                            "等待授权"
                        } else {
                            "离线"
                        })
                        .tone(if online {
                            Tone::Success
                        } else {
                            Tone::Warning
                        });
                        if online {
                            if ui.button("选择").small().clicked() {
                                self.selected = Some(device.serial.clone());
                            }
                            if ui.button("投屏").small().primary().clicked() {
                                self.start_mirror(device.serial.clone(), ui);
                            }
                        }
                    });
                });
            }
        });
        ui.card().w_fill().p(16).gap(8).children(|ui| {
            ui.heading("无线连接");
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.host)
                    .placeholder("手机 IP 或主机名");
                ui.number_input(&mut self.port, 1..=65535);
                if ui.button("连接").primary().clicked() {
                    self.connect(false, ui);
                }
            });
            ui.row().w_fill().gap(8).children(|ui| {
                ui.number_input(&mut self.pairing_port, 1..=65535);
                ui.text_input(&mut self.pair_code).placeholder("6 位配对码");
                if ui.button("配对").clicked() {
                    self.connect(true, ui);
                }
            });
        });
        if let Some(serial) = self.selected_serial() {
            ui.card().w_fill().p(16).gap(8).children(|ui| {
                ui.heading("当前设备");
                ui.text(&serial);
                ui.row().gap(8).children(|ui| {
                    if ui.button("应用").clicked() {
                        self.page = Page::Apps;
                        self.load_apps(ui);
                    }
                    if ui.button("文件").clicked() {
                        self.page = Page::Files;
                        self.load_files(ui);
                    }
                    if ui.button("终端").clicked() {
                        self.page = Page::Terminal;
                    }
                    let recording_active = self.recordings.iter().any(|recording| {
                        recording.serial == serial
                            && ["starting", "recording", "stopping"].contains(&recording.status)
                    });
                    if ui
                        .button(if recording_active {
                            "停止录屏"
                        } else {
                            "开始录屏"
                        })
                        .clicked()
                    {
                        self.toggle_recording(serial.clone(), ui);
                    }
                    if ui.button("截图").clicked() {
                        let backend = Arc::clone(&self.backend);
                        let sender = self.sender.clone();
                        let waker = ui.waker();
                        thread::spawn(move || {
                            let result = backend.screenshot(&serial).and_then(|path| {
                                open_path(&path).map(|_| format!("截图已保存：{path}"))
                            });
                            let _ = sender.send(UiEvent::Operation(result));
                            waker.wake();
                        });
                    }
                });
            });
        }
    }

    fn draw_apps(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading("设备应用");
            ui.spacer();
            ui.text_input(&mut self.app_search)
                .placeholder("搜索应用名称或包名");
            if ui.button("刷新").clicked() {
                self.load_apps(ui);
            }
        });
        let query = self.app_search.to_lowercase();
        let apps = self.apps.clone();
        ui.card().w_fill().p(12).gap(6).children(|ui| {
            for app in apps.into_iter().filter(|app| {
                format!("{} {}", app.label, app.package)
                    .to_lowercase()
                    .contains(&query)
            }) {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.column().gap(2).children(|ui| {
                        ui.text(app.label);
                        ui.text(&app.package).muted();
                    });
                    ui.spacer();
                    if ui.button("在手机打开").small().clicked() {
                        let request = backend::LaunchRequest {
                            serial: self.selected_serial().unwrap_or_default(),
                            package: app.package,
                            user: app.user,
                            activity: app.activity,
                            new_display: false,
                            landscape: false,
                        };
                        let backend = Arc::clone(&self.backend);
                        let sender = self.sender.clone();
                        let waker = ui.waker();
                        thread::spawn(move || {
                            let _ = sender.send(UiEvent::Operation(
                                backend.launch_app(request).map(|_| "应用已启动".into()),
                            ));
                            waker.wake();
                        });
                    }
                });
            }
            if self.apps.is_empty() {
                ui.empty("尚未加载应用")
                    .description("请选择已连接设备后刷新应用。");
            }
        });
    }

    fn draw_files(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading("设备文件");
            ui.spacer();
            ui.text_input(&mut self.file_path).placeholder("/sdcard");
            if ui.button("打开").primary().clicked() {
                self.load_files(ui);
            }
        });
        ui.text_input(&mut self.file_search)
            .placeholder("筛选文件名");
        let query = self.file_search.to_lowercase();
        let files = self.files.clone();
        ui.card().w_fill().p(12).gap(6).children(|ui| {
            for entry in files
                .into_iter()
                .filter(|entry| entry.name.to_lowercase().contains(&query))
            {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.text(format_args!(
                        "{}{}",
                        if entry.kind == "directory" {
                            "📁 "
                        } else {
                            ""
                        },
                        entry.name
                    ));
                    ui.text(if entry.kind == "directory" {
                        "目录"
                    } else {
                        "文件"
                    })
                    .muted();
                    ui.spacer();
                    if entry.kind == "directory" && ui.button("进入").small().clicked() {
                        self.file_path = entry.path.clone();
                        self.load_files(ui);
                    }
                    if entry.kind != "directory" && ui.button("预览").small().clicked() {
                        let backend = Arc::clone(&self.backend);
                        let serial = self.selected_serial().unwrap_or_default();
                        let path = entry.path;
                        let sender = self.sender.clone();
                        let waker = ui.waker();
                        thread::spawn(move || {
                            let result = backend
                                .preview_file(&serial, &path)
                                .and_then(|path| open_path(&path).map(|_| "已打开文件".into()));
                            let _ = sender.send(UiEvent::Operation(result));
                            waker.wake();
                        });
                    }
                });
            }
            if self.files.is_empty() {
                ui.empty("目录为空或尚未连接设备")
                    .description("输入设备路径后点击打开。");
            }
        });
    }

    fn draw_terminal(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading("交互式终端");
            ui.spacer();
            if self.terminal_id.is_none() && ui.button("新建设备终端").primary().clicked() {
                self.open_terminal(ui);
            }
            if self.terminal_id.is_some() && ui.button("关闭").clicked() {
                if let Some(id) = self.terminal_id.take() {
                    let _ = self.backend.close_terminal(&id);
                }
            }
        });
        ui.text("终端会话在页面切换时保留，关闭会结束对应进程。")
            .muted();
        ui.card().w_fill().p(12).gap(8).children(|ui| {
            ui.textarea(&mut self.terminal_output)
                .multiline(18)
                .read_only();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.terminal_input)
                    .placeholder("输入命令");
                if ui.button("发送").primary().clicked() {
                    if let Some(id) = &self.terminal_id {
                        let input = std::mem::take(&mut self.terminal_input);
                        let _ = self.backend.write_terminal(id, &(input + "\n"));
                    }
                }
            });
        });
    }

    fn draw_settings(&mut self, ui: &mut Ui<'_>) {
        ui.heading("设置");
        ui.text("配置修改后自动保存，投屏参数在下次启动会话时生效。")
            .muted();
        ui.card().w_fill().p(16).gap(10).children(|ui| {
            if ui
                .switch(&mut self.settings.audio, "转发设备音频")
                .changed()
            {
                self.save_settings(ui);
            }
            if ui
                .switch(
                    &mut self.settings.native_mirror,
                    "Rust 投屏（USB 画面与点击）",
                )
                .changed()
            {
                self.save_settings(ui);
            }
            if ui
                .switch(&mut self.settings.auto_connect, "启动时重连历史无线设备")
                .changed()
            {
                self.save_settings(ui);
            }
            ui.text_input(&mut self.settings.save_dir)
                .placeholder("录屏与截图保存目录");
            if ui.button("保存设置").primary().clicked() {
                self.save_settings(ui);
            }
            ui.text(format_args!("配置文件：{}", self.config_path))
                .muted();
        });
    }

    fn save_settings(&mut self, ui: &Ui<'_>) {
        let settings = self.settings.clone();
        let backend = Arc::clone(&self.backend);
        let sender = self.sender.clone();
        let waker = ui.waker();
        thread::spawn(move || {
            let result = backend.save_settings(settings).map(|_| "设置已保存".into());
            let _ = sender.send(UiEvent::Operation(result));
            waker.wake();
        });
    }

    fn draw_tasks(&mut self, ui: &mut Ui<'_>) {
        ui.heading("任务中心");
        for recording in self.recordings.clone() {
            ui.card().w_fill().p(12).children(|ui| {
                ui.text(format!(
                    "录屏 · {} · {}",
                    recording.serial, recording.status
                ));
                ui.text(&recording.path).muted();
            });
        }
        if self.recordings.is_empty() {
            ui.empty("还没有录屏任务")
                .description("录屏状态和保存位置会显示在这里。");
        }
    }
}

impl App for NativeApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.poll();
        ui.request_repaint_after(Duration::from_secs(3));
        if !self.requested_initial_refresh {
            self.requested_initial_refresh = true;
            self.refresh(ui);
        } else if self.last_refresh.elapsed() >= Duration::from_secs(3) {
            self.refresh(ui);
        }
        ui.column().fill().p(24).gap(16).children(|ui| {
            self.draw_navigation(ui);
            if let Some(error) = &self.error {
                ui.alert(error).danger();
            }
            if let Some(notice) = &self.notice {
                ui.alert(notice).success();
            }
            match self.page {
                Page::Devices => self.draw_devices(ui),
                Page::Apps => self.draw_apps(ui),
                Page::Files => self.draw_files(ui),
                Page::Terminal => self.draw_terminal(ui),
                Page::Settings => self.draw_settings(ui),
                Page::Tasks => self.draw_tasks(ui),
            }
            if self.busy {
                ui.text("正在处理…").muted();
            }
        });
    }
}

pub fn run() -> Result<()> {
    let data_dir = app_data_dir();
    let save_dir = data_dir.join("recordings");
    let backend = Arc::new(Backend::new(data_dir, tools_dir(), save_dir)?);
    let accent = Color::hex(0xa8401f);
    let light = Theme::light().with_accent(accent);
    let dark = Theme::dark().with_accent(Color::hex(0xf0ac8b));
    let app = NativeApp::new(Arc::clone(&backend))?;
    let icon =
        Bitmap::from_png(include_bytes!("../icons/icon.png")).map_err(|error| error.to_string())?;
    let result = cpui::run(
        Options::new("Rscrcpy")
            .size(1120, 760)
            .min_size(760, 520)
            .themes(light, dark)
            .app_id("app.rscrcpy.desktop")
            .icon(icon)
            .appearance(Appearance::System),
        app,
    );
    backend.shutdown();
    result.map_err(|error| error.to_string())
}
