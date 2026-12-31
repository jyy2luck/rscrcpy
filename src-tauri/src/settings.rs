use super::*;
use backend::{Bootstrap, Profile, Settings};
use cpui::{FileDialog, FileDialogOutcome, Waker};
use serde_json::{json, Value};
use std::{sync::mpsc, thread};

#[derive(Clone, Copy)]
enum Control {
    Check,
    Switch,
    Number(u64, u64),
    Choice(&'static [&'static str]),
    Text,
    Path,
    Lines,
}
use Control::*;

type Field = (&'static str, &'static str, Control);

#[rustfmt::skip]
const GROUPS: &[(&str, &[Field])] = &[
    ("连接与控制", &[
        ("autoConnect", "启动时重连历史无线设备", Check),
        ("autoMirror", "设备连接后自动投屏", Check),
        ("floatControl", "投屏／录屏时打开浮动控制栏", Check),
        ("concurrency", "并发任务上限", Number(1, 16)),
    ]),
    ("录屏", &[
        ("--record-format", "视频格式", Choice(&["mp4", "mkv"])),
        ("--record-orientation", "录制方向", Choice(&["0", "90", "180", "270"])),
        ("--time-limit", "最长时长（秒，0 为不限）", Number(0, 86400)),
        ("--no-video-playback", "录制时不显示投屏画面", Switch),
        ("--no-audio-playback", "录制时不播放声音", Switch),
    ]),
    ("画面", &[
        ("nativeMirror", "Rust 投屏（USB 画面与点击）", Switch),
        ("maxSize", "最大尺寸", Number(0, 8192)),
        ("maxFps", "帧率上限", Number(0, 240)),
        ("bitrateMbps", "视频码率 (Mbps)", Number(1, 100)),
        ("--video-codec", "视频编码", Choice(&["h264", "h265", "av1"])),
        ("--video-encoder", "视频编码器", Text),
        ("--display-id", "设备显示器 ID", Text),
        ("--display-orientation", "显示方向", Choice(&["0", "90", "180", "270", "flip0", "flip90", "flip180", "flip270"])),
        ("--crop", "裁剪（宽:高:X:Y）", Text),
        ("--angle", "旋转角度", Text),
        ("--video-buffer", "视频缓冲 (ms)", Text),
    ]),
    ("音频", &[
        ("audio", "转发设备音频", Switch),
        ("--audio-dup", "保留设备声音", Switch),
        ("--audio-source", "音频源", Choice(&["output", "playback", "mic", "mic-unprocessed", "mic-camcorder", "mic-voice-recognition", "mic-voice-communication", "voice-call", "voice-call-uplink", "voice-call-downlink"])),
        ("--audio-codec", "音频编码", Choice(&["opus", "aac", "flac", "raw"])),
        ("--audio-bit-rate", "音频码率（如 128K）", Text),
        ("--audio-buffer", "音频缓冲 (ms)", Text),
        ("--audio-output-buffer", "音频输出缓冲 (ms)", Text),
    ]),
    ("设备", &[
        ("stayAwake", "充电时保持唤醒", Switch),
        ("showTouches", "展示触摸点", Switch),
        ("--keep-active", "保持活跃", Switch),
        ("--turn-screen-off", "投屏时关闭手机屏幕", Switch),
        ("--power-off-on-close", "投屏结束后熄屏", Switch),
        ("--no-power-on", "投屏时不自动亮屏", Switch),
        ("--screen-off-timeout", "屏幕超时（秒）", Text),
    ]),
    ("输入", &[
        ("--mouse", "鼠标模式", Choice(&["sdk", "uhid", "aoa", "disabled"])),
        ("--mouse-bind", "鼠标绑定", Text),
        ("--keyboard", "键盘模式", Choice(&["sdk", "uhid", "aoa", "disabled"])),
        ("--prefer-text", "优先文本注入", Switch),
        ("--raw-key-events", "原始按键事件", Switch),
        ("--gamepad", "游戏手柄", Choice(&["uhid", "aoa", "disabled"])),
        ("--no-clipboard-autosync", "关闭剪贴板自动同步", Switch),
    ]),
    ("投屏窗口", &[
        ("--window-width", "宽度", Text),
        ("--window-height", "高度", Text),
        ("--window-x", "横坐标", Text),
        ("--window-y", "纵坐标", Text),
        ("--always-on-top", "始终置顶", Switch),
        ("--window-borderless", "无边框", Switch),
        ("--fullscreen", "全屏", Switch),
        ("--disable-screensaver", "禁用屏幕保护", Switch),
        ("--background-color", "背景色（如 000000）", Text),
    ]),
    ("应用独立显示器", &[
        ("--new-display", "分辨率／DPI（如 1920x1080/160）", Text),
        ("--display-ime-policy", "输入法显示策略", Choice(&["local", "fallback", "hide"])),
        ("--no-vd-destroy-content", "关闭时保留应用内容", Switch),
    ]),
    ("文件与工具", &[
        ("saveDir", "文件保存目录", Path),
        ("adbPath", "ADB 可执行文件", Path),
        ("scrcpyPath", "scrcpy 可执行文件", Path),
    ]),
    ("高级参数", &[
        ("extraArgs", "追加 scrcpy 参数", Lines),
        ("environment", "工具环境变量（JSON 对象）", Lines),
    ]),
];

#[derive(Default)]
pub(super) struct Preferences {
    serial: Option<String>,
    app: Option<String>,
    group: usize,
    form: Option<Form>,
    saving: Option<mpsc::Receiver<Result<Bootstrap>>>,
    next_edit: Option<Waker>,
    save_error: Option<String>,
    import: Option<String>,
}

// Keep only explicit overrides in a profile so disabling one immediately reveals its parent.
struct Form {
    parent: Value,
    values: Value,
}

fn prepare(mut values: Value) -> Value {
    if let Some(args) = values["extraArgs"].as_array() {
        values["extraArgs"] = Value::String(
            args.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    if values["environment"].is_object() {
        values["environment"] = Value::String(format!("{:#}", values["environment"]));
    }
    values
}

impl Form {
    fn load(
        backend: &Backend,
        runtime: &Bootstrap,
        serial: Option<&str>,
        app: Option<&str>,
    ) -> Result<Self> {
        let (parent, values) = match serial {
            None => (Value::Null, json!(runtime.settings)),
            Some(serial) => {
                let (base, profile) = if let Some(app) = app {
                    (
                        backend.effective_settings(serial, None)?,
                        runtime.config.app_profiles.get(&format!("{serial}/{app}")),
                    )
                } else {
                    (
                        runtime.settings.clone(),
                        runtime.config.profiles.get(serial),
                    )
                };
                (
                    json!(base),
                    Value::Object(profile.cloned().unwrap_or_default()),
                )
            }
        };
        if !values["scrcpyOptions"].is_null() && !values["scrcpyOptions"].is_object() {
            return Err("scrcpyOptions 应为参数对象。".into());
        }
        Ok(Self {
            parent: prepare(parent),
            values: prepare(values),
        })
    }

    fn payload(&self) -> Result<Value> {
        let mut values = self.values.clone();
        if values["scrcpyOptions"].is_null() {
            values["scrcpyOptions"] = json!({});
        }
        if let Some(text) = values["extraArgs"].as_str() {
            values["extraArgs"] = json!(text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>());
        }
        if let Some(text) = values["environment"].as_str() {
            let env: std::collections::BTreeMap<String, String> = serde_json::from_str(text)
                .map_err(|e| format!("环境变量需填写键和值均为字符串的 JSON 对象。{e}"))?;
            values["environment"] = json!(env);
        }
        Ok(values)
    }

    fn field(&mut self, ui: &mut Ui<'_>, (key, label, kind): Field) -> bool {
        let global = self.parent.is_null();
        let (base, values) = if key.starts_with("--") {
            (
                &self.parent["scrcpyOptions"],
                &mut self.values["scrcpyOptions"],
            )
        } else {
            (&self.parent, &mut self.values)
        };
        let mut changed = false;
        let update = if global {
            if matches!(kind, Check) {
                edit(ui, key, label, kind, &values[key], true)
            } else {
                ui.field(label)
                    .children(|ui| edit(ui, key, label, kind, &values[key], true))
            }
        } else {
            let mut enabled = !values[key].is_null();
            ui.column().w_fill().gap(6).children(|ui| {
                ui.row().w_fill().gap(6).children(|ui| {
                    ui.text(label).w_fill();
                    if ui
                        .checkbox(&mut enabled, "独立设置")
                        .aria_label(format!("{label} 独立设置"))
                        .changed()
                    {
                        if enabled {
                            values[key] = base
                                .get(key)
                                .filter(|value| !value.is_null())
                                .cloned()
                                .unwrap_or(Value::Bool(false));
                        } else if let Some(map) = values.as_object_mut() {
                            map.remove(key);
                        }
                        changed = true;
                    }
                });
                let current = if enabled { &values[key] } else { &base[key] };
                edit(ui, key, label, kind, current, enabled)
            })
        };
        if let Some(value) = update {
            values[key] = value;
            return true;
        }
        changed
    }
}

fn edit(
    ui: &mut Ui<'_>,
    key: &str,
    label: &str,
    kind: Control,
    current: &Value,
    enabled: bool,
) -> Option<Value> {
    match kind {
        Check => {
            let mut value = current.as_bool().unwrap_or_default();
            ui.checkbox(&mut value, label)
                .changed()
                .then_some(Value::Bool(value))
        }
        Switch => {
            let mut value = current.as_bool().unwrap_or_default();
            ui.switch(&mut value, "")
                .aria_label(label)
                .disabled(!enabled)
                .changed()
                .then_some(Value::Bool(value))
        }
        Number(min, max) => {
            let mut value = current
                .as_u64()
                .or_else(|| current.as_str()?.parse().ok())
                .unwrap_or(min);
            ui.number_input(&mut value, min..=max)
                .w_fill()
                .aria_label(label)
                .disabled(!enabled)
                .changed()
                .then(|| json!(value))
        }
        Choice(choices) => {
            let number;
            let mut text = match current {
                Value::Number(n) => {
                    number = n.to_string();
                    number.as_str()
                }
                _ => current.as_str().unwrap_or_default(),
            };
            let mut options = vec![("", "使用默认值")];
            options.extend(choices.iter().map(|s| (*s, *s)));
            if !text.is_empty() && !choices.contains(&text) {
                options.push((text, text));
            }
            ui.select(&mut text, &options)
                .w_fill()
                .aria_label(label)
                .disabled(!enabled)
                .changed()
                .then(|| json!(text))
        }
        Text | Path | Lines => {
            let mut text = match current {
                Value::Number(number) => number.to_string(),
                _ => current.as_str().unwrap_or_default().to_owned(),
            };
            let mut edited = false;
            ui.row().w_fill().gap(8).children(|ui| {
                let input = match kind {
                    Lines => ui.textarea(&mut text).multiline(4),
                    Path => ui
                        .text_input(&mut text)
                        .clearable()
                        .placeholder(if key == "saveDir" {
                            "文件保存目录"
                        } else {
                            "留空使用自带工具"
                        }),
                    _ => ui
                        .text_input(&mut text)
                        .clearable()
                        .placeholder("使用默认值"),
                };
                edited = input
                    .w_fill()
                    .aria_label(label)
                    .disabled(!enabled)
                    .changed();
                if matches!(kind, Path) {
                    let dir = key == "saveDir";
                    if ui
                        .button(if dir { "选择目录" } else { "选择文件" })
                        .disabled(!enabled)
                        .clicked()
                    {
                        let dialog = if dir {
                            FileDialog::open_folder()
                        } else {
                            FileDialog::open_file()
                        };
                        ui.show_file_dialog(key, dialog.title(label));
                    }
                    if enabled {
                        if let Some(path) = chosen(ui, key) {
                            text = path;
                            edited = true;
                        }
                    }
                }
            });
            edited.then_some(Value::String(text))
        }
    }
}

fn chosen(ui: &mut Ui<'_>, key: &str) -> Option<String> {
    match ui.file_dialog_outcome(key) {
        Some(FileDialogOutcome::Chosen([path])) => match path.to_str() {
            Some(path) => return Some(path.to_owned()),
            None => {
                ui.toast("路径不是有效的 UTF-8 文本，请更换路径。").danger();
            }
        },
        Some(FileDialogOutcome::Unavailable) => {
            ui.toast("无法打开系统文件选择器。").danger();
        }
        _ => {}
    }
    None
}

impl NativeApp {
    pub(super) fn configure(&mut self, serial: String, app: Option<String>) {
        self.page = Page::Settings;
        self.switch_scope(Some(serial), app);
        if self.preferences.save_error.is_none() {
            self.preferences.group = 2;
        }
    }

    fn switch_scope(&mut self, serial: Option<String>, app: Option<String>) {
        self.flush_settings();
        if let Some(error) = &self.preferences.save_error {
            self.error = Some(format!("请先修正未保存的配置。{error}"));
            return;
        }
        let group = self.preferences.group.max(usize::from(serial.is_some()));
        self.preferences = Preferences {
            serial,
            app,
            group,
            ..Default::default()
        };
    }

    pub(super) fn invalidate_settings(&mut self) {
        if self.preferences.save_error.is_none() && self.preferences.saving.is_none() {
            self.preferences.form = None;
        }
    }

    fn queue_settings(&mut self, waker: Waker) {
        let prefs = &mut self.preferences;
        prefs.save_error = None;
        if prefs.saving.is_some() {
            prefs.next_edit = Some(waker);
            return;
        }
        let Some(form) = &prefs.form else {
            return;
        };
        let values = match form.payload() {
            Ok(values) => values,
            Err(error) => {
                prefs.save_error = Some(error);
                return;
            }
        };
        let serial = prefs.serial.clone();
        let app = prefs.app.clone();
        let backend = self.backend.clone();
        let (sender, rx) = mpsc::channel();
        prefs.saving = Some(rx);
        thread::spawn(move || {
            let result = match serial {
                Some(serial) => serde_json::from_value::<Profile>(values)
                    .map_err(|e| e.to_string())
                    .and_then(|profile| backend.save_profile(&serial, app.as_deref(), profile)),
                None => serde_json::from_value::<Settings>(values)
                    .map_err(|e| e.to_string())
                    .and_then(|settings| backend.save_settings(settings)),
            };
            let _ = sender.send(result);
            waker.wake();
        });
    }

    fn finish_settings(&mut self, result: Result<Bootstrap>) {
        self.preferences.saving = None;
        match result {
            Ok(runtime) => self.runtime = runtime,
            Err(error) => self.preferences.save_error = Some(error),
        }
        if let Some(waker) = self.preferences.next_edit.take() {
            self.queue_settings(waker);
        }
    }

    pub(super) fn poll_settings(&mut self) {
        if let Some(rx) = &self.preferences.saving {
            match rx.try_recv() {
                Ok(result) => self.finish_settings(result),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finish_settings(Err("保存进程已退出".into()))
                }
            }
        }
    }

    pub(super) fn flush_settings(&mut self) {
        while let Some(rx) = self.preferences.saving.take() {
            self.finish_settings(rx.recv().unwrap_or_else(|_| Err("保存进程已退出".into())));
        }
    }

    fn scope_controls(&mut self, ui: &mut Ui<'_>) {
        let mut serial = self.preferences.serial.clone();
        let mut app = self.preferences.app.clone();
        let mut scopes = vec![(None, "全局配置".to_owned())];
        scopes.extend(
            self.devices
                .iter()
                .map(|device| (Some(device.serial.clone()), device.label())),
        );
        if serial.is_some() && !scopes.iter().any(|(s, _)| s == &serial) {
            scopes.push((serial.clone(), serial.clone().unwrap_or_default()));
        }
        let width = if ui.available_width() < 790. {
            204
        } else {
            240
        };
        ui.flow().w_fill().gap(8).children(|ui| {
            if ui
                .select(&mut serial, &scopes)
                .aria_label("配置范围")
                .w(width)
                .changed()
            {
                self.switch_scope(serial.clone(), None);
                app = None;
            }
            if let Some(device) = &serial {
                let prefix = format!("{device}/");
                let mut apps = vec![(None, "设备配置".to_owned())];
                apps.extend(self.runtime.config.app_profiles.keys().filter_map(|key| {
                    let name = key.strip_prefix(&prefix)?;
                    Some((Some(name.to_owned()), name.to_owned()))
                }));
                if let Some(current) = &app {
                    if !apps.iter().any(|(a, _)| a == &app) {
                        apps.push((app.clone(), current.clone()));
                    }
                }
                if ui
                    .select(&mut app, &apps)
                    .w(width)
                    .aria_label("应用配置范围")
                    .changed()
                {
                    self.switch_scope(serial.clone(), app);
                }
            }
            if ui.button("导出").clicked() {
                ui.show_file_dialog(
                    "export-settings",
                    FileDialog::save_file()
                        .file_name("rscrcpy-config.json")
                        .filter("配置 JSON", &["json"]),
                );
            }
            if ui.button("导入旧版／新版").clicked() {
                ui.show_file_dialog(
                    "import-settings",
                    FileDialog::open_file().filter("配置 JSON", &["json"]),
                );
            }
            if ui
                .button(if self.preferences.serial.is_none() {
                    "重置全局"
                } else {
                    "恢复继承"
                })
                .clicked()
            {
                ui.open_dialog("reset-settings");
            }
        });
        ui.text(if self.preferences.serial.is_none() {
            "全局设置供所有设备使用。"
        } else {
            "勾选「独立设置」的项目才会覆盖上层配置，未勾选的项目持续继承。"
        })
        .muted();
    }

    fn settings_dialogs(&mut self, ui: &mut Ui<'_>) {
        if let Some(path) = chosen(ui, "export-settings") {
            self.flush_settings();
            if let Some(error) = &self.preferences.save_error {
                self.error = Some(format!("当前配置尚未保存：{error}"));
            } else {
                match self.backend.export_config(&path) {
                    Ok(()) => self.notice = Some("配置已导出".into()),
                    Err(error) => self.error = Some(error),
                }
            }
        }
        if let Some(path) = chosen(ui, "import-settings") {
            self.preferences.import = Some(path);
            ui.open_dialog("import-settings");
        }
        if let Some(path) = &self.preferences.import {
            if ui
                .alert_dialog("import-settings", "导入配置？")
                .description(format!(
                    "导入会替换当前配置和设备历史，原始文件不会被修改。建议先导出备份。\n{path}"
                ))
                .danger()
                .confirm("确认导入")
                .cancel("取消")
                .confirmed()
            {
                let path = self.preferences.import.take().unwrap();
                self.flush_settings();
                match self.backend.import_config(&path) {
                    Ok(runtime) => {
                        self.runtime = runtime;
                        self.preferences = Preferences::default();
                        self.notice = Some("配置导入成功".into());
                        self.refresh(ui);
                    }
                    Err(error) => self.error = Some(error),
                }
            } else if ui.dialog_dismissed("import-settings") {
                self.preferences.import = None;
            }
        }
        let global = self.preferences.serial.is_none();
        if ui
            .alert_dialog(
                "reset-settings",
                if global {
                    "重置全局设置？"
                } else {
                    "恢复继承？"
                },
            )
            .description(if global {
                "会保留设备记录和独立配置。"
            } else {
                "会清除当前独立配置，恢复继承上层设置。"
            })
            .danger()
            .confirm("确认")
            .cancel("取消")
            .confirmed()
        {
            self.flush_settings();
            match self.backend.reset_profile(
                self.preferences.serial.as_deref(),
                self.preferences.app.as_deref(),
            ) {
                Ok(runtime) => {
                    self.runtime = runtime;
                    self.preferences.form = None;
                    self.preferences.save_error = None;
                    self.notice = Some(
                        if global {
                            "全局设置已重置"
                        } else {
                            "已恢复继承"
                        }
                        .into(),
                    );
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(super) fn draw_settings(&mut self, ui: &mut Ui<'_>) {
        self.poll_settings();
        ui.card()
            .p(14)
            .gap(8)
            .children(|ui| self.scope_controls(ui));
        self.settings_dialogs(ui);
        let prefs = &mut self.preferences;
        let global = prefs.serial.is_none();
        let narrow = ui.available_width() < 840.;
        let groups: Vec<_> = GROUPS
            .iter()
            .enumerate()
            .skip(usize::from(!global))
            .map(|(i, &(label, _))| {
                let short = match label {
                    "连接与控制" => "连接",
                    "投屏窗口" => "窗口",
                    "应用独立显示器" => "独立显示",
                    "文件与工具" => "工具",
                    "高级参数" => "高级",
                    _ => label,
                };
                (i, if narrow { short } else { label })
            })
            .chain([(GROUPS.len(), "关于")])
            .collect();
        ui.tabs(&mut prefs.group, &groups)
            .line()
            .aria_label("设置分组");
        if prefs.group == GROUPS.len() {
            self.draw_about(ui);
            return;
        }
        if prefs.form.is_none() {
            match Form::load(
                &self.backend,
                &self.runtime,
                prefs.serial.as_deref(),
                prefs.app.as_deref(),
            ) {
                Ok(form) => prefs.form = Some(form),
                Err(error) => {
                    ui.alert(format!("无法载入配置：{error}")).danger();
                    return;
                }
            }
        }
        let form = prefs.form.as_mut().unwrap();
        let mut changed = false;
        ui.key((&prefs.serial, &prefs.app, prefs.group), |ui| {
            ui.scroll().fill().scrollbar_gutter().children(|ui| {
                let (title, fields) = GROUPS[prefs.group];
                ui.card().p(18).gap(16).children(|ui| {
                    ui.heading(title);
                    if title == "高级参数" {
                        ui.text("每行一个完整参数，例如 --video-codec=h265。值中有空格时直接填写，无需 shell 引号。").muted();
                    }
                    let controls = |ui: &mut Ui<'_>| {
                        for &field in fields {
                            let key = field.0;
                            if !global && matches!(key, "adbPath" | "scrcpyPath" | "environment") {
                                continue;
                            }
                            if key == "nativeMirror" && (!self.runtime.native_mirror_available || prefs.app.is_some()) {
                                continue;
                            }
                            changed |= ui.key(key, |ui| form.field(ui, field));
                        }
                    };
                    if global && title == "文件与工具" {
                        ui.form().children(controls);
                    } else {
                        let columns = if matches!(title, "高级参数" | "文件与工具") {
                            1
                        } else if ui.available_width() >= 950. { 3 } else { 2 };
                        ui.grid_cols(columns).w_fill().gap(18).children(controls);
                    }
                });
            });
        });
        if changed {
            self.queue_settings(ui.waker());
        }
        if let Some(error) = &self.preferences.save_error {
            let retry = ui.row().w_fill().gap(8).children(|ui| {
                ui.alert(format!("自动保存失败：{error}")).danger();
                ui.button("重试").clicked()
            });
            if retry {
                self.queue_settings(ui.waker());
            }
        } else {
            ui.text(if self.preferences.saving.is_some() {
                "正在自动保存…"
            } else {
                "修改后自动保存，投屏参数在下次启动会话时应用。"
            })
            .muted();
        }
        ui.text(format_args!("配置文件：{}", self.runtime.config_path))
            .selectable()
            .muted()
            .text_sm();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_tests::{click, fixture};

    #[test]
    fn settings_controls_save_and_restore_inheritance() {
        let root = tempfile::tempdir().unwrap();
        let mut app = fixture(root.path());
        let mut ctx = cpui::Context::new(options("Test").themes.0);
        let mut target = cpui::Offscreen::new(1140., 780., 1.).unwrap();
        app.page = Page::Settings;
        ctx.frame(&mut target, &mut app);
        click(&mut app, &mut ctx, &mut target, "启动时重连历史无线设备");
        app.flush_settings();
        assert!(app.runtime.settings.auto_connect);

        let serial = app.selected.clone().unwrap();
        app.configure(serial.clone(), None);
        ctx.frame(&mut target, &mut app);
        for overridden in [true, false] {
            click(&mut app, &mut ctx, &mut target, "最大尺寸 独立设置");
            app.flush_settings();
            assert_eq!(
                app.runtime.config.profiles[&serial].contains_key("maxSize"),
                overridden
            );
        }
    }

    #[test]
    fn serial_autosave_preserves_edits_and_scopes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_owned();
        let backend = Arc::new(Backend::new(path.clone(), path.clone(), path).unwrap());
        let mut app = NativeApp::new(backend.clone()).unwrap();
        let waker = Waker::new(|| {});
        let mut form = Form::load(&backend, &app.runtime, None, None).unwrap();
        form.values["extraArgs"] = json!("--video-codec=h265\n");
        form.values["environment"] = json!("[]");
        app.preferences.form = Some(form);
        app.queue_settings(waker.clone());
        assert!(app
            .preferences
            .save_error
            .as_ref()
            .unwrap()
            .contains("JSON"));
        assert!(!std::path::Path::new(&app.runtime.config_path).exists());

        for size in [1000, 1400, 1800] {
            let values = &mut app.preferences.form.as_mut().unwrap().values;
            values["maxSize"] = size.into();
            values["environment"] = json!("{\n  \"ADB_TRACE\":\"all\"\n}");
            app.queue_settings(waker.clone());
        }
        app.configure("phone".into(), None);
        assert_eq!(app.runtime.settings.max_size, 1800);
        assert_eq!(app.runtime.settings.environment["ADB_TRACE"], "all");
        assert_eq!(app.runtime.settings.extra_args, ["--video-codec=h265"]);
        let mut form = Form::load(&backend, &app.runtime, Some("phone"), None).unwrap();
        assert_eq!(form.parent["maxSize"], 1800);
        assert_eq!(form.values, json!({}));
        form.values["audio"] = false.into();
        app.preferences.form = Some(form);
        app.queue_settings(waker.clone());
        app.configure("phone".into(), Some("com.example@0".into()));
        let mut form =
            Form::load(&backend, &app.runtime, Some("phone"), Some("com.example@0")).unwrap();
        assert_eq!(form.parent["audio"], false);
        form.values["scrcpyOptions"] = json!({"--video-codec":"av1"});
        app.preferences.form = Some(form);
        app.queue_settings(waker);
        app.flush_settings();
        assert!(app.runtime.settings.audio);
        assert_eq!(app.runtime.config.profiles["phone"]["audio"], false);
        assert_eq!(
            app.runtime.config.app_profiles["phone/com.example@0"]["scrcpyOptions"]
                ["--video-codec"],
            "av1"
        );
    }
}
