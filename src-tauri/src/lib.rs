mod about;
mod apps;
mod backend;
mod controls;
mod devices;
mod files;
mod settings;
mod tasks;
mod terminal;
mod update;
mod wireless;
use update::Update;

use backend::{Backend, Device, RecordingInfo, SessionInfo, TransferRequest};
use cpui::{App, Appearance, Bitmap, Color, IconName, Options, Theme, Tone, Ui, Window};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

fn remember_scroll(ui: &mut Ui<'_>, table: cpui::Response, offset: &mut f32) {
    if let Some(metrics) = ui.scroll_metrics(&table) {
        *offset = metrics.offset;
    } else if *offset > 0. {
        ui.set_scroll_offset(&table, *offset);
    }
}

type Result<T> = std::result::Result<T, String>;
const INITIAL_SIZE: (u32, u32) = (1240, 860);
const APP_ID: &str = "app.rscrcpy.desktop";
const INTERVAL: Duration = Duration::from_secs(3);

enum UiEvent {
    Checked(Result<Option<String>>),
    Progress(String),
    Downloaded(String, Result<update::Package>),
    Refresh(
        Result<Vec<Device>>,
        Result<Vec<SessionInfo>>,
        Result<Vec<RecordingInfo>>,
    ),
    Devices(devices::Event),
    Controls(controls::Event),
    Apps(apps::Event),
    Files(files::Event),
    Tasks(tasks::Event),
    Terminal(terminal::Event),
    Wireless(wireless::Event),
    Operation(Result<String>),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Devices,
    Apps,
    Files,
    Terminal,
    Settings,
}

fn app_data_dir() -> Result<PathBuf> {
    let root = dirs::config_dir().ok_or("找不到用户配置目录")?;
    // Keep any settings already saved by the first native release.
    let native = root.join(if cfg!(target_os = "linux") {
        "rscrcpy"
    } else {
        "Rscrcpy"
    });
    Ok(if native.join("settings.json").is_file() {
        native
    } else {
        root.join(APP_ID)
    })
}

fn tools_dir() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            for dir in ["tools", "../Resources/tools", "../../resources/tools"] {
                let path = parent.join(dir);
                if path
                    .join(format!("adb{}", env::consts::EXE_SUFFIX))
                    .is_file()
                {
                    return path;
                }
            }
        }
    }
    #[cfg(debug_assertions)]
    {
        let prepared = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/target/tools");
        if prepared.is_dir() {
            return prepared;
        }
    }
    PathBuf::from("tools")
}

fn open_path(path: &str) -> Result<()> {
    open::that_detached(path).map_err(|e| e.to_string())
}

fn reveal(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ());
    #[cfg(windows)]
    let result = std::process::Command::new("explorer.exe")
        .arg("/select,")
        .arg(path)
        .spawn()
        .map(|_| ());
    #[cfg(not(any(target_os = "macos", windows)))]
    let result = open::that_detached(path.parent().ok_or("找不到文件目录")?);
    result.map_err(|e| e.to_string())
}

impl Device {
    fn name(&self) -> &str {
        if !self.remark.is_empty() {
            &self.remark
        } else if !self.model.is_empty() {
            &self.model
        } else {
            "Android 设备"
        }
    }
    fn label(&self) -> String {
        format!("{} · {}", self.name(), self.serial)
    }
    fn online(&self) -> bool {
        self.status == "device"
    }
}

struct NativeApp {
    update: Update,
    backend: Arc<Backend>,
    runtime: backend::Bootstrap,
    icon: Bitmap,
    appearance: Appearance,
    devices: Vec<Device>,
    recordings: Vec<RecordingInfo>,
    sessions: Vec<SessionInfo>,
    page: Page,
    selected: Option<String>,
    error: Option<String>,
    notice: Option<String>,
    refresh_error: Option<String>,
    refreshing: bool,
    refresh_pending: bool,
    initial: bool,
    last_refresh: Instant,
    results: mpsc::Receiver<UiEvent>,
    sender: mpsc::Sender<UiEvent>,
    focus_main: bool,
    controls: controls::Controls,
    fleet: devices::Fleet,
    wireless: wireless::Wireless,
    apps: apps::Apps,
    files: files::FileBrowser,
    terminals: terminal::Terminals,
    preferences: settings::Preferences,
    tasks: tasks::Tasks,
}

impl NativeApp {
    fn new(backend: Arc<Backend>) -> Result<Self> {
        let runtime = backend.bootstrap()?;
        let appearance =
            match fs::read_to_string(Path::new(&runtime.config_path).with_file_name("theme"))
                .as_deref()
            {
                Ok("dark") => Appearance::Dark,
                Ok("light") => Appearance::Light,
                _ => Appearance::System,
            };
        let (sender, results) = mpsc::channel();
        Ok(Self {
            update: if cfg!(test) {
                Update::Idle
            } else {
                Update::Start
            },
            backend,
            runtime,
            appearance,
            sender,
            results,
            icon: Bitmap::from_png(include_bytes!("../icons/icon.png"))
                .map_err(|e| e.to_string())?,
            devices: vec![],
            recordings: vec![],
            sessions: vec![],
            page: Page::Devices,
            selected: None,
            error: None,
            notice: None,
            refresh_error: None,
            refreshing: false,
            refresh_pending: false,
            initial: true,
            last_refresh: Instant::now() - INTERVAL,
            focus_main: false,
            controls: Default::default(),
            fleet: Default::default(),
            wireless: Default::default(),
            apps: Default::default(),
            files: Default::default(),
            terminals: Default::default(),
            preferences: Default::default(),
            tasks: Default::default(),
        })
    }

    fn selected_serial(&self) -> Option<String> {
        self.selected.clone()
    }

    fn select_device(&mut self, ui: &Ui<'_>, serial: Option<String>) {
        if self.selected == serial {
            return;
        }
        self.selected = serial;
        self.apps = Default::default();
        self.reset_files();
        self.load_page(ui);
    }

    fn load_page(&mut self, ui: &Ui<'_>) {
        match self.page {
            Page::Apps if !self.apps.loaded && self.apps.pending.is_none() => self.load_apps(ui),
            Page::Files if self.files.needs_load() => self.load_files(ui),
            _ => {}
        }
    }

    fn navigate(&mut self, ui: &Ui<'_>, page: Page) {
        if self.page != page {
            self.flush_settings();
            self.page = page;
            self.load_page(ui);
        }
    }

    fn spawn(&self, ui: &Ui<'_>, job: impl FnOnce(Arc<Backend>) -> UiEvent + Send + 'static) {
        let backend = self.backend.clone();
        let sender = self.sender.clone();
        let waker = ui.waker();
        thread::spawn(move || {
            let _ = sender.send(job(backend));
            waker.wake();
        });
    }

    fn refresh(&mut self, ui: &Ui<'_>) {
        if self.refreshing {
            self.refresh_pending = true;
            return;
        }
        self.refreshing = true;
        self.last_refresh = Instant::now();
        self.spawn(ui, |b| {
            UiEvent::Refresh(b.list_devices(), b.sessions(), b.list_recordings())
        });
    }

    fn poll(&mut self, ui: &mut Ui<'_>) {
        while let Ok(event) = self.results.try_recv() {
            match event {
                UiEvent::Refresh(devices, sessions, recordings) => {
                    self.refreshing = false;
                    if std::mem::take(&mut self.refresh_pending) {
                        self.refresh(ui);
                    }
                    let mut errors = vec![];
                    match sessions {
                        Ok(list) => self.update_sessions(ui, list),
                        Err(e) => errors.push(e),
                    }
                    match recordings {
                        Ok(list) => self.update_recordings(ui, list),
                        Err(e) => errors.push(e),
                    }
                    match devices {
                        Ok(list) => {
                            self.update_devices(ui, list);
                            self.initial = false;
                        }
                        Err(e) => errors.push(e),
                    }
                    self.refresh_error = (!errors.is_empty()).then(|| errors.join("\n"));
                }
                UiEvent::Checked(result) => {
                    let manual = matches!(self.update, Update::Checking(true));
                    self.update = Update::Idle;
                    match result {
                        Ok(Some(tag)) => self.update = Update::Available(tag),
                        Ok(None) if manual => self.notice = Some("没有更新的正式版本".into()),
                        Err(e) if manual => self.error = Some(format!("检查更新失败：{e}")),
                        _ => {}
                    }
                }
                UiEvent::Progress(label) => self.update = Update::Downloading(label),
                UiEvent::Downloaded(tag, result) => {
                    self.update = match result {
                        Ok(package) => Update::Ready(tag, package),
                        Err(e) => {
                            self.error = Some(format!("下载更新失败：{e}"));
                            Update::Available(tag)
                        }
                    }
                }
                UiEvent::Operation(result) => {
                    match result {
                        Ok(message) if !message.is_empty() => self.notice = Some(message),
                        Err(e) => self.error = Some(e),
                        _ => {}
                    }
                    self.refresh(ui);
                }
                UiEvent::Devices(e) => self.device_event(ui, e),
                UiEvent::Controls(e) => self.control_event(e),
                UiEvent::Apps(e) => self.app_event(ui, e),
                UiEvent::Files(e) => self.file_event(ui, e),
                UiEvent::Tasks(e) => self.task_event(ui, e),
                UiEvent::Terminal(e) => self.terminal_event(ui, e),
                UiEvent::Wireless(e) => self.wireless_event(ui, e),
            }
        }
    }

    fn draw_navigation(&mut self, ui: &mut Ui<'_>) {
        let bar = ui.title_bar_insets();
        let controls = cfg!(windows);
        let available =
            ui.window_size().0 - bar.left - bar.right - if controls { 120. } else { 0. };
        let compact = available < 890.;
        ui.row()
            .w_fill()
            .bg_surface()
            .min_h(bar.height)
            .pl(bar.left + 12.)
            .pr(bar.right + 12.)
            .py(6)
            .gap(if compact { 3 } else { 8 })
            .drag_window()
            .children(|ui| {
                let home = if compact {
                    ui.button("Rscrcpy")
                        .ghost()
                        .icon(&self.icon)
                        .icon_only()
                        .tooltip("Rscrcpy")
                        .clicked()
                } else {
                    let (_, hit) = ui.row().gap(9).children_with_response(|ui| {
                        ui.image(&self.icon).size(36, 36);
                        ui.column().gap(0).children(|ui| {
                            ui.title("Rscrcpy").text_size(17);
                            ui.text("Android 工作空间").text_size(12).muted();
                        });
                    });
                    hit.clicked()
                };
                if home {
                    self.navigate(ui, Page::Devices);
                }
                let mut page = self.page;
                if ui
                    .tabs(
                        &mut page,
                        &[
                            (Page::Devices, "设备"),
                            (Page::Apps, "应用"),
                            (Page::Files, "文件"),
                            (Page::Terminal, "终端"),
                            (Page::Settings, "设置"),
                        ],
                    )
                    .line()
                    .aria_label("工作空间")
                    .changed()
                {
                    self.navigate(ui, page);
                }
                ui.spacer();
                if ui
                    .button("刷新")
                    .icon(IconName::Refresh)
                    .icon_only()
                    .ghost()
                    .tooltip("刷新设备列表")
                    .loading(self.refreshing && self.initial)
                    .clicked()
                {
                    self.refresh(ui);
                }
                if ui
                    .button("连接设备")
                    .icon(IconName::Plus)
                    .primary()
                    .when(compact, |button| button.icon_only().tooltip("连接设备"))
                    .clicked()
                {
                    self.open_connect(ui);
                }
                if ui
                    .select(
                        &mut self.appearance,
                        &[
                            (Appearance::System, "跟随系统"),
                            (Appearance::Light, "浅色"),
                            (Appearance::Dark, "深色"),
                        ],
                    )
                    .w(114)
                    .aria_label("界面主题")
                    .changed()
                {
                    ui.set_appearance(self.appearance);
                    let name = match self.appearance {
                        Appearance::Dark => "dark",
                        Appearance::Light => "light",
                        _ => "system",
                    };
                    if let Err(e) = fs::write(
                        Path::new(&self.runtime.config_path).with_file_name("theme"),
                        name,
                    ) {
                        self.error = Some(e.to_string());
                    }
                }
                let tasks = ui
                    .button(format!("任务  {}", self.task_count()))
                    .icon(IconName::List)
                    .ghost()
                    .response();
                self.tasks.task_button = tasks.rect();
                if tasks.clicked() {
                    ui.open_dialog("tasks");
                }
                if controls {
                    ui.row().gap(8).children(|ui| {
                        if ui
                            .button("最小化")
                            .icon(IconName::Minus)
                            .icon_only()
                            .ghost()
                            .tab_stop(false)
                            .tooltip("最小化")
                            .clicked()
                        {
                            ui.minimize_window();
                        }
                        let maximized = ui.window_maximized();
                        let (label, icon) = if maximized {
                            ("还原", IconName::WindowRestore)
                        } else {
                            ("最大化", IconName::WindowMaximize)
                        };
                        if ui
                            .button(label)
                            .icon(icon)
                            .icon_only()
                            .ghost()
                            .tooltip(label)
                            .tab_stop(false)
                            .maximize_button()
                            .clicked()
                        {
                            ui.set_window_maximized(!maximized);
                        }
                        if ui
                            .button("关闭")
                            .icon(IconName::Close)
                            .icon_only()
                            .ghost()
                            .tab_stop(false)
                            .tooltip("关闭")
                            .clicked()
                        {
                            ui.request_close();
                        }
                    });
                }
            });
    }

    fn draw_header(&mut self, ui: &mut Ui<'_>) {
        if let Some(e) = &self.refresh_error {
            ui.alert(e).danger();
        }
        if matches!(self.page, Page::Apps | Page::Files | Page::Terminal) {
            let mut serial = self.selected_serial();
            let mut options: Vec<_> = self
                .devices
                .iter()
                .filter(|d| d.online())
                .map(|d| (Some(d.serial.clone()), d.label()))
                .collect();
            if options.is_empty() {
                options.push((None, "连接设备后选择".into()));
            }
            ui.card().w_fill().p(14).children(|ui| {
                ui.row().w_fill().gap(12).children(|ui| {
                    ui.text("当前设备");
                    if ui
                        .select(&mut serial, &options)
                        .w(325)
                        .disabled(self.selected.is_none())
                        .aria_label("当前设备")
                        .changed()
                    {
                        self.select_device(ui, serial);
                    }
                    if self.selected.is_some() {
                        ui.badge("已连接").tone(Tone::Success);
                    } else {
                        ui.text("尚未连接").muted();
                    }
                    ui.spacer();
                    if ui
                        .button("浮动控制栏")
                        .disabled(self.selected.is_none())
                        .clicked()
                    {
                        if let Some(s) = self.selected_serial() {
                            self.open_control(ui, &s);
                        }
                    }
                });
            });
        }
    }

    fn main_window(&mut self, ui: &mut Ui<'_>) {
        self.poll(ui);
        if !self.refreshing && self.last_refresh.elapsed() >= INTERVAL {
            self.refresh(ui);
        }
        ui.request_repaint_after(
            INTERVAL
                .saturating_sub(self.last_refresh.elapsed())
                .max(Duration::from_millis(100)),
        );
        let compact = ui.window_size().1 < 680.;
        ui.column().fill().gap(0).children(|ui| {
            self.draw_navigation(ui);
            ui.column()
                .fill()
                .px(if compact { 14 } else { 24 })
                .pt(if compact { 10 } else { 22 })
                .pb(8)
                .gap(if compact { 8 } else { 16 })
                .children(|ui| {
                    self.draw_header(ui);
                    ui.key(self.page, |ui| match self.page {
                        Page::Devices => self.draw_devices(ui),
                        Page::Apps => self.draw_apps(ui),
                        Page::Files => self.draw_files(ui),
                        Page::Terminal => self.draw_terminal(ui),
                        Page::Settings => self.draw_settings(ui),
                    });
                    if self.page != Page::Settings {
                        self.session_strip(ui);
                    }
                    ui.row().w_fill().gap(10).children(|ui| {
                        ui.text("每 3 秒检测设备状态").muted().text_size(12);
                        self.update_status(ui);
                        ui.spacer();
                        if ui
                            .button("打开保存目录")
                            .icon(IconName::Folder)
                            .ghost()
                            .small()
                            .clicked()
                        {
                            if let Err(e) = self
                                .backend
                                .output_dir(None)
                                .and_then(|path| open_path(&path.to_string_lossy()))
                            {
                                self.error = Some(e);
                            }
                        }
                    });
                });
        });
        self.update_dialog(ui);
        self.draw_connect(ui);
        self.draw_tasks(ui);
        self.poll_settings();
    }
}

impl App for NativeApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == Window::MAIN {
            self.main_window(ui);
        } else {
            self.draw_floating(ui);
        }
        self.handle_picker(ui);
        if let Some(e) = self.error.take() {
            ui.toast(e).danger().duration(Duration::from_secs(8));
        }
        if let Some(message) = self.notice.take() {
            ui.toast(message).success();
        }
    }

    fn update(&mut self, app: &mut cpui::AppControl<'_>) {
        if app.windows().is_empty() {
            app.quit();
        } else if std::mem::take(&mut self.focus_main) {
            app.focus_window(Window::MAIN);
        }
    }
    fn close_requested(&mut self, window: Window) -> bool {
        if window == Window::MAIN {
            self.flush_settings();
            self.cancel_qr();
        }
        true
    }
}

fn options(title: &str) -> Options {
    let mut light = Theme::light().with_accent(Color::hex(0xa8401f));
    let mut dark = Theme::dark().with_accent(Color::hex(0xf0ac8b));
    light.background = Color::hex(0xf6f7f8);
    light.foreground = Color::hex(0x20272b);
    light.muted = Color::hex(0xf0f2f3);
    light.muted_foreground = Color::hex(0x5d6870);
    light.border = Color::hex(0xdfe4e7);
    dark.background = Color::hex(0x171e23);
    dark.surface = Color::hex(0x202a31);
    dark.muted = Color::hex(0x29363f);
    dark.foreground = Color::hex(0xe9eef1);
    dark.muted_foreground = Color::hex(0xb2bec7);
    dark.border = Color::hex(0x42505a);
    Options::new(title).themes(light, dark).app_id(APP_ID)
}

pub fn run() -> Result<()> {
    let data_dir = app_data_dir()?;
    let save_dir = dirs::picture_dir()
        .unwrap_or_else(|| data_dir.clone())
        .join("Rscrcpy");
    let backend = Arc::new(Backend::new(data_dir, tools_dir(), save_dir)?);
    let app = NativeApp::new(backend.clone())?;
    let result = cpui::run(
        options("Rscrcpy")
            .size(INITIAL_SIZE.0, INITIAL_SIZE.1)
            .integrated_title_bar(true)
            .decorations(!cfg!(windows))
            .min_size(780, 580)
            .icon(app.icon.clone())
            .appearance(app.appearance),
        app,
    );
    backend.shutdown();
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod ui_tests;
