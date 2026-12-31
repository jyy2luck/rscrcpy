use super::*;
use backend::{RecordingRequest, TransferEvent};
use cpui::{FileDialog, FileDialogOutcome};
use std::collections::{HashMap, HashSet, VecDeque};

cpui::actions! { enum TaskAction { Open="open-tasks" } }
cpui::actions! { enum Saved { Recording="reveal-recording", Screenshot="open-screenshot-folder" } }

#[derive(Default)]
pub(super) struct Tasks {
    pub(super) install_button: cpui::Rect,
    pub(super) task_button: cpui::Rect,
    flight: Option<Instant>,
    transfers: Vec<TransferEvent>,
    running: HashMap<String, (String, String)>,
    queue: VecDeque<TransferRequest>,
    recording_busy: HashSet<String>,
    pickers: HashMap<Window, Vec<String>>,
    upload: Option<(Vec<String>, Vec<String>, String)>,
    screenshot: PathBuf,
    recording: String,
}

pub(super) enum Event {
    Transfer(TransferEvent),
    Recording(String, Result<Option<RecordingInfo>>),
    Screenshot(Result<String>),
    Clipboard(Result<Vec<u8>>),
}

impl RecordingInfo {
    pub(super) fn in_progress(&self) -> bool {
        matches!(self.status, "starting" | "recording" | "stopping")
    }
}

fn recording_request(serial: String, s: backend::Settings) -> RecordingRequest {
    let option = |k: &str| s.scrcpy_options.get(k);
    let number = |k: &str| {
        option(k)
            .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
            .unwrap_or(0)
    };
    let playback = |k: &str| !option(k).and_then(|v| v.as_bool()).unwrap_or_default();
    RecordingRequest {
        serial,
        audio: s.audio,
        format: option("--record-format")
            .and_then(|v| v.as_str())
            .filter(|f| !f.is_empty())
            .unwrap_or("mp4")
            .to_string(),
        orientation: number("--record-orientation") as u16,
        time_limit: number("--time-limit") as u32,
        video_playback: playback("--no-video-playback"),
        audio_playback: playback("--no-audio-playback"),
    }
}

fn status(s: &str) -> &str {
    match s {
        "scanning" => "扫描中",
        "running" => "执行中",
        "completed" => "已完成",
        "cancelled" => "已取消",
        "error" => "失败",
        "starting" => "正在启动",
        "recording" => "正在录屏",
        "stopping" => "正在保存",
        _ => s,
    }
}

impl NativeApp {
    pub(super) fn active_recording(&self, serial: &str) -> Option<&RecordingInfo> {
        self.recordings
            .iter()
            .find(|r| r.serial == serial && r.in_progress())
    }

    pub(super) fn recording_busy(&self, serial: &str) -> bool {
        self.tasks.recording_busy.contains(serial)
            || self
                .active_recording(serial)
                .is_some_and(|r| r.status == "stopping")
    }

    pub(super) fn toggle_recording(&mut self, ui: &Ui<'_>, serial: String) {
        if self.recording_busy(&serial) {
            return;
        }
        let id = self.active_recording(&serial).map(|r| r.id.clone());
        self.tasks.recording_busy.insert(serial.clone());
        self.spawn(ui, move |b| {
            let result = if let Some(id) = id {
                b.stop_recording(&id).map(|_| None)
            } else {
                b.effective_settings(&serial, None)
                    .and_then(|s| b.start_recording(recording_request(serial.clone(), s)))
                    .map(Some)
            };
            UiEvent::Tasks(Event::Recording(serial, result))
        });
    }

    pub(super) fn update_recordings(&mut self, ui: &mut Ui<'_>, list: Vec<RecordingInfo>) {
        for r in &list {
            if self
                .recordings
                .iter()
                .any(|old| old.id == r.id && old.status == r.status)
            {
                continue;
            }
            if r.status == "completed" {
                self.tasks.recording = r.id.clone();
                ui.toast("录屏已保存")
                    .key("saved-recording")
                    .description(&r.path)
                    .success()
                    .duration(Duration::from_secs(8))
                    .action("定位文件", Saved::Recording);
            } else if r.status == "error" {
                self.error = Some(
                    r.error
                        .clone()
                        .unwrap_or_else(|| "录屏失败，请查看录屏日志。".into()),
                );
            }
        }
        self.recordings = list;
    }

    pub(super) fn task_count(&self) -> usize {
        self.tasks.running.len()
            + self.tasks.queue.len()
            + self.recordings.iter().filter(|r| r.in_progress()).count()
    }

    pub(super) fn pick_sources(&mut self, ui: &mut Ui<'_>, serials: Vec<String>, install: bool) {
        if serials.is_empty() {
            return;
        }
        self.tasks.pickers.insert(ui.window(), serials);
        if install {
            ui.show_file_dialog(
                "apk",
                FileDialog::open_files().filter("Android 安装包", &["apk"]),
            );
        } else {
            ui.show_file_dialog("push", FileDialog::open_files());
        }
    }

    pub(super) fn handle_picker(&mut self, ui: &mut Ui<'_>) {
        for key in ["apk", "push"] {
            let Some(outcome) = ui.file_dialog_outcome(key) else {
                continue;
            };
            let Some(serials) = self.tasks.pickers.remove(&ui.window()) else {
                continue;
            };
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    let sources: Vec<_> = paths
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                    if key == "apk" {
                        let before = self.task_count();
                        for serial in serials {
                            self.transfer(
                                ui,
                                TransferRequest {
                                    serial,
                                    direction: "install".into(),
                                    sources: sources.clone(),
                                    destination: String::new(),
                                    overwrite: false,
                                },
                            );
                        }
                        let accepted = self.task_count().saturating_sub(before);
                        if accepted > 0 {
                            let name = if paths.len() == 1 {
                                paths[0]
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            } else {
                                format!("{} 个 APK", paths.len())
                            };
                            if ui.window() == Window::MAIN {
                                ui.toast("已发起安装")
                                    .description(format!("{name} · {accepted} 台设备"))
                                    .duration(Duration::from_secs(3))
                                    .action("查看任务", TaskAction::Open);
                                if self.page == Page::Apps
                                    && ui.theme().motion_enabled(cpui::MotionEffect::Feedback)
                                {
                                    self.tasks.flight = Some(Instant::now());
                                    ui.request_repaint();
                                }
                            } else {
                                ui.toast("已发起安装").description(name);
                            }
                        }
                    } else {
                        self.tasks.upload = Some((serials, sources, "/sdcard/Download".into()));
                        ui.open_dialog("destination");
                    }
                }
                FileDialogOutcome::Unavailable => {
                    self.error = Some("无法打开系统文件选择器".into())
                }
                _ => {}
            }
        }
        if ui.window() != Window::MAIN {
            return;
        }
        ui.dialog("destination")
            .title("批量推送文件")
            .children(|ui| {
                let Some((serials, sources, path)) = &mut self.tasks.upload else {
                    return;
                };
                ui.text(format!(
                    "推送 {} 个文件至 {} 台设备",
                    sources.len(),
                    serials.len()
                ));
                ui.text_input(path).w_fill().aria_label("设备目标目录");
                ui.row().w_fill().justify_end().gap(10).children(|ui| {
                    if ui.button("取消").clicked() {
                        ui.close_dialog("destination");
                    }
                    if ui.button("开始").primary().clicked() {
                        if let Some((serials, sources, destination)) = self.tasks.upload.take() {
                            for serial in serials {
                                self.transfer(
                                    ui,
                                    TransferRequest {
                                        serial,
                                        direction: "upload".into(),
                                        sources: sources.clone(),
                                        destination: destination.clone(),
                                        overwrite: false,
                                    },
                                );
                            }
                        }
                        ui.close_dialog("destination");
                    }
                });
            });
    }

    pub(super) fn transfer(&mut self, ui: &Ui<'_>, request: TransferRequest) {
        self.tasks.queue.push_back(request);
        self.pump_transfers(ui);
    }

    fn pump_transfers(&mut self, ui: &Ui<'_>) {
        while self.tasks.running.len() < self.runtime.settings.concurrency.clamp(1, 16) as usize {
            let Some(req) = self.tasks.queue.pop_front() else {
                break;
            };
            let origin = (req.serial.clone(), req.direction.clone());
            let tx = self.sender.clone();
            let wake = ui.waker();
            match self.backend.start_transfer(req, move |e| {
                tx.send(UiEvent::Tasks(Event::Transfer(e)))
                    .map_err(|e| e.to_string())?;
                wake.wake();
                Ok(())
            }) {
                Ok(id) => {
                    self.tasks.running.insert(id, origin);
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    pub(super) fn task_event(&mut self, ui: &mut Ui<'_>, event: Event) {
        match event {
            Event::Recording(serial, result) => {
                self.tasks.recording_busy.remove(&serial);
                match result {
                    Ok(Some(r)) => {
                        self.recordings.retain(|old| old.id != r.id);
                        self.recordings.insert(0, r);
                        if self.runtime.settings.float_control {
                            self.open_control(ui, &serial);
                        }
                    }
                    Ok(None) => {
                        if let Some(r) = self
                            .recordings
                            .iter_mut()
                            .find(|r| r.serial == serial && r.in_progress())
                        {
                            r.status = "stopping";
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
                self.refresh(ui);
            }
            Event::Clipboard(result) => match result.and_then(|bytes| {
                cpui::ClipboardImage::from_png(bytes).ok_or("设备截图无效".into())
            }) {
                Ok(image) => {
                    ui.copy_image(image);
                    self.notice = Some("截图已复制到剪贴板".into());
                }
                Err(e) => self.error = Some(e),
            },
            Event::Screenshot(result) => match result {
                Ok(path) => {
                    self.tasks.screenshot = PathBuf::from(&path);
                    ui.toast("截图已保存")
                        .key("saved-screenshot")
                        .description(path)
                        .success()
                        .action("打开文件夹", Saved::Screenshot);
                }
                Err(e) => self.error = Some(e),
            },
            Event::Transfer(e) => {
                if !matches!(e.status.as_str(), "scanning" | "running") {
                    if let Some((serial, direction)) = self.tasks.running.remove(&e.id) {
                        if self.selected.as_ref() == Some(&serial) {
                            if direction == "upload" && !self.files.needs_load() {
                                self.load_files(ui);
                            }
                            if direction == "install"
                                && (self.apps.loaded || self.apps.pending.is_some())
                            {
                                self.load_apps(ui);
                            }
                        }
                    }
                    if e.status == "completed" {
                        self.notice = Some("任务已完成".into());
                    }
                    if let Some(err) = &e.error {
                        self.error = Some(format!("{} {err}", e.file));
                    }
                    self.pump_transfers(ui);
                }
                if let Some(t) = self.tasks.transfers.iter_mut().find(|t| t.id == e.id) {
                    *t = e;
                } else {
                    self.tasks.transfers.insert(0, e);
                }
            }
        }
    }

    fn reveal_recording(&mut self, id: &str) {
        if let Err(e) = self.backend.recording_path(id).and_then(|p| reveal(&p)) {
            self.error = Some(e);
        }
    }

    pub(super) fn draw_tasks(&mut self, ui: &mut Ui<'_>) {
        if ui.action(TaskAction::Open) {
            ui.open_dialog("tasks");
        }
        if let Some(start) = self.tasks.flight {
            let t = start.elapsed().as_secs_f32() / 0.46;
            let from = self.tasks.install_button;
            let to = self.tasks.task_button;
            if t < 1. && from.w > 0. && to.w > 0. {
                let x = (from.x + from.w / 2.) * (1. - t) + (to.x + to.w / 2.) * t;
                let y =
                    (from.y + from.h / 2.) * (1. - t).powi(2) + (to.y + to.h / 2.) * (2. - t) * t;
                let size = 26. - 12. * t;
                let color = ui.theme().accent;
                ui.overlay(cpui::Place::At(x - size / 2., y - size / 2.))
                    .children(|ui| {
                        ui.icon(IconName::Package).size(size).text_color(color);
                    });
                ui.request_repaint();
            } else {
                self.tasks.flight = None;
            }
        }
        if ui.action(Saved::Recording) {
            self.reveal_recording(&self.tasks.recording.clone());
        }
        if ui.action(Saved::Screenshot) {
            if let Some(p) = self.tasks.screenshot.parent() {
                if let Err(e) = open_path(&p.to_string_lossy()) {
                    self.error = Some(e);
                }
            }
        }
        ui.sheet("tasks")
            .title("任务中心")
            .size(480)
            .children(|ui| {
                ui.scroll().fill().gap(12).children(|ui| {
                    if self.recordings.is_empty()
                        && self.tasks.transfers.is_empty()
                        && self.task_count() == 0
                    {
                        ui.empty("还没有任务")
                            .description("录屏、文件传输和 APK 安装进度会显示在这里。");
                    }
                    if !self.recordings.is_empty() {
                        ui.heading("录屏");
                    }
                    for r in self.recordings.clone() {
                        ui.key(&r.id, |ui| {
                            ui.row().w_fill().children(|ui| {
                                ui.text(format!("{} · {}", status(r.status), r.serial));
                                ui.spacer();
                                if matches!(r.status, "starting" | "recording")
                                    && ui
                                        .button("停止录屏")
                                        .disabled(self.recording_busy(&r.serial))
                                        .clicked()
                                {
                                    self.toggle_recording(ui, r.serial.clone());
                                }
                                if r.status == "completed" && ui.button("定位文件").clicked() {
                                    self.reveal_recording(&r.id);
                                }
                            });
                            ui.text(&r.path).muted().selectable();
                            if r.status == "stopping" {
                                ui.text("正在完成文件写入，请等待保存。").muted();
                            }
                            if let Some(e) = &r.error {
                                ui.alert(e).danger();
                            }
                            ui.separator();
                        });
                    }
                    if !self.tasks.transfers.is_empty() || !self.tasks.queue.is_empty() {
                        ui.row().w_fill().children(|ui| {
                            ui.heading("文件与安装");
                            ui.spacer();
                            if ui.button("清除已结束").ghost().clicked() {
                                self.tasks
                                    .transfers
                                    .retain(|t| self.tasks.running.contains_key(&t.id));
                            }
                        });
                    }
                    for t in &self.tasks.transfers {
                        ui.key(&t.id, |ui| {
                            ui.row().w_fill().children(|ui| {
                                ui.text(format!(
                                    "{} · {}/{} 项",
                                    status(&t.status),
                                    t.files_done,
                                    t.files_total
                                ));
                                ui.spacer();
                                if self.tasks.running.contains_key(&t.id)
                                    && ui.button("取消").clicked()
                                {
                                    if let Err(e) = self.backend.cancel_transfer(&t.id) {
                                        self.error = Some(e);
                                    }
                                }
                            });
                            ui.text(if t.file.is_empty() {
                                "正在扫描文件…"
                            } else {
                                &t.file
                            })
                            .muted();
                            if let Some(e) = &t.error {
                                ui.alert(e).danger();
                            }
                            ui.progress(if t.status == "completed" {
                                1.
                            } else {
                                t.done as f64 / t.total.max(1) as f64
                            });
                        });
                    }
                    let mut cancel = None;
                    for (i, t) in self.tasks.queue.iter().enumerate() {
                        ui.row().w_fill().children(|ui| {
                            ui.text(format!("等待中 · {}", t.serial));
                            ui.spacer();
                            if ui.button("取消").clicked() {
                                cancel = Some(i);
                            }
                        });
                    }
                    if let Some(i) = cancel {
                        self.tasks.queue.remove(i);
                    }
                });
            });
    }
}

#[test]
fn queued_apk_shows_feedback_only_after_selection() {
    let root = tempfile::tempdir().unwrap();
    let mut app = ui_tests::fixture(root.path());
    app.page = Page::Apps;
    // Keep the transfer queued so this test never invokes adb.
    app.runtime.settings.concurrency = 1;
    app.tasks.running.insert("busy".into(), Default::default());
    let mut ctx = cpui::Context::new(
        options("Rscrcpy")
            .themes
            .0
            .with_motion_effect(cpui::MotionEffect::Popup, false),
    );
    let mut target = cpui::Offscreen::new(1140., 780., 1.).unwrap();
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    for chosen in [false, true] {
        let b = app.tasks.install_button;
        let point = Some((b.x + b.w / 2., b.y + b.h / 2.));
        ctx.input.pointer = point;
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(&mut target, &mut app);
        ctx.input.pointer = point;
        ctx.input.down = false;
        ctx.input.released = true;
        let (id, _) = ctx.frame(&mut target, &mut app).file_dialog.unwrap();
        ctx.input.file_dialog = Some((
            id,
            if chosen {
                vec!["demo.apk".into()]
            } else {
                vec![]
            },
        ));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.tasks.queue.len(), usize::from(chosen));
        assert_eq!(app.tasks.flight.is_some(), chosen);
    }
    app.tasks.flight = Some(Instant::now() - Duration::from_millis(150));
    ctx.frame(&mut target, &mut app);
    assert!(ui_tests::visible(&ctx, "查看任务"));
    ui_tests::write_snapshot(&target, "install");
    ui_tests::click(&mut app, &mut ctx, &mut target, "查看任务");
    assert!(ui_tests::visible(&ctx, "任务中心"));
}

#[test]
fn uses_recording_profile_options() {
    let s=serde_json::from_value(serde_json::json!({"audio":true,"scrcpyOptions":{"--no-audio-playback":true,"--time-limit":"22","--record-orientation":90}})).unwrap();
    let r = recording_request("usb".into(), s);
    assert!(r.audio && !r.audio_playback && r.video_playback);
    assert_eq!((r.orientation, r.time_limit), (90, 22));
}
