use super::*;
use std::collections::HashMap;

const ACTIONS: &[(&str, &str)] = &[
    ("back", "返回"),
    ("home", "主页"),
    ("recent", "最近任务"),
    ("notification", "通知栏"),
    ("power", "电源"),
    ("screenOff", "熄屏"),
    ("rotatePortrait", "竖屏"),
    ("rotateLandscape", "横屏"),
    ("volumeUp", "音量＋"),
    ("volumeDown", "音量－"),
    ("mute", "静音"),
    ("screenshot", "截图"),
    ("record", "录屏"),
    ("apps", "应用"),
    ("install", "安装 APK"),
    ("files", "文件"),
    ("terminal", "终端"),
    ("reboot", "重启设备"),
];

#[derive(Default)]
pub(super) struct Controls {
    floating: HashMap<Window, String>,
    busy: HashMap<String, &'static str>,
}

pub(super) struct Event(String, Result<()>);

fn actions(saved: &[String]) -> Vec<(&'static str, &'static str)> {
    let mut ordered = Vec::with_capacity(ACTIONS.len());
    for id in saved
        .iter()
        .map(String::as_str)
        .chain(ACTIONS.iter().map(|a| a.0))
    {
        if let Some(action) = ACTIONS.iter().find(|a| a.0 == id) {
            if !ordered.contains(action) {
                ordered.push(*action);
            }
        }
    }
    ordered
}

impl NativeApp {
    pub(super) fn open_control(&mut self, ui: &mut Ui<'_>, serial: &str) {
        if let Err(error) = backend::validate_serial(serial) {
            self.error = Some(error);
            return;
        }
        let window = Window::named(("control", serial));
        self.controls.floating.insert(window, serial.to_owned());
        let options = options(&format!("Rscrcpy · 设备控制 · {serial}"))
            .icon(self.icon.clone())
            .parent(Window::MAIN)
            .always_on_top(true)
            .size(560, 220)
            .min_size(360, 180);
        ui.open_window(window, options);
    }

    pub(super) fn draw_floating(&mut self, ui: &mut Ui<'_>) {
        let Some(serial) = self.controls.floating.get(&ui.window()).cloned() else {
            ui.close_window();
            return;
        };
        let device = self.devices.iter().find(|d| d.serial == serial);
        let title = device.map_or_else(|| serial.clone(), Device::label);
        let online = device.is_some_and(Device::online);
        ui.scroll().fill().p(14).gap(12).children(|ui| {
            ui.row().w_fill().gap(10).children(|ui| {
                ui.text(title).truncate().w_fill();
                if !online {
                    ui.badge("离线").tone(Tone::Warning);
                }
            });
            self.control_bar(ui, &serial, true);
        });
    }

    pub(super) fn control_event(&mut self, event: Event) {
        self.controls.busy.remove(&event.0);
        if let Err(error) = event.1 {
            self.error = Some(error);
        }
    }

    pub(super) fn control_bar(&mut self, ui: &mut Ui<'_>, serial: &str, floating: bool) {
        let online = self
            .devices
            .iter()
            .any(|d| d.serial == serial && d.online());
        let busy = self.controls.busy.get(serial).copied();
        let recording = self.active_recording(serial).map(|r| r.status);
        let order = actions(&self.runtime.config.control_order);
        let compact = !floating || ui.window_size().0 < 500.;
        let mut moved = None;
        let mut clicked = None;
        ui.flow().w_fill().gap(7).children(|ui| {
            for &(id, label) in &order {
                ui.key(id, |ui| {
                    let active = id == "record" && recording.is_some();
                    let text = match (id, recording) {
                        ("record", Some("stopping")) => "正在保存…",
                        ("record", Some(_)) => "停止录屏",
                        _ => label,
                    };
                    let response = ui
                        .button(text)
                        .when(compact, |button| button.small())
                        .when(active || id == "reboot", |b| b.danger())
                        .loading(busy == Some(id) || id == "record" && self.recording_busy(serial))
                        .disabled(busy.is_some() || !online && !active)
                        .when(!floating, |b| b.tooltip(format!("{label} · 拖拽排序")))
                        .response();
                    if !floating && online && busy.is_none() {
                        if ui.drag_source(&response, || id) {
                            ui.drag_preview(|ui| {
                                ui.text(label);
                            });
                        }
                        if let Some(source) = ui.drop_target::<&'static str>(&response).drop() {
                            if source != id {
                                moved = Some((source, id));
                            }
                        }
                    }
                    if response.clicked() {
                        clicked = Some(id);
                    }
                });
            }
        });
        if let Some((source, target)) = moved {
            let mut ids = order
                .iter()
                .filter(|a| a.0 != source)
                .map(|a| a.0.to_owned())
                .collect::<Vec<_>>();
            if let Some(i) = ids.iter().position(|a| a == target) {
                ids.insert(i, source.to_owned());
                match self.backend.save_control_order(ids.clone()) {
                    Ok(()) => self.runtime.config.control_order = ids,
                    Err(error) => self.error = Some(error),
                }
            }
        }
        let dialog = ("reboot", serial);
        if clicked == Some("reboot") {
            ui.open_dialog(dialog);
            clicked = None;
        }
        if ui
            .alert_dialog(dialog, "重启设备？")
            .description(format!("确定重启 {serial}？正在进行的任务会中断。"))
            .cancel("取消")
            .confirm("重启设备")
            .danger()
            .confirmed()
            && online
            && busy.is_none()
        {
            clicked = Some("reboot");
        }
        let Some(id) = clicked else { return };
        let serial = serial.to_owned();
        match id {
            "apps" | "files" | "terminal" => {
                let page = match id {
                    "apps" => Page::Apps,
                    "files" => Page::Files,
                    _ => Page::Terminal,
                };
                self.select_device(ui, Some(serial));
                self.navigate(ui, page);
                if floating {
                    self.focus_main = true;
                    ui.waker().wake();
                }
            }
            "record" => self.toggle_recording(ui, serial),
            "install" => self.pick_sources(ui, vec![serial], true),
            _ => {
                self.controls.busy.insert(serial.clone(), id);
                let sender = self.sender.clone();
                self.spawn(ui, move |backend| {
                    let result = if id == "screenshot" {
                        backend.screenshot(&serial).and_then(|path| {
                            let data = fs::read(&path)
                                .map_err(|e| format!("截图已保存至 {path}，复制失败：{e}"))?;
                            sender
                                .send(UiEvent::Tasks(tasks::Event::Clipboard(Ok(data))))
                                .map_err(|e| e.to_string())
                        })
                    } else {
                        backend.control_device(&serial, id)
                    };
                    UiEvent::Controls(Event(serial, result))
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_control_order_keeps_valid_actions_once_and_appends_new_ones() {
        let order = actions(&[
            "record".into(),
            "invalid".into(),
            "record".into(),
            "back".into(),
        ]);
        assert_eq!(&order[..2], &[("record", "录屏"), ("back", "返回")]);
        assert_eq!(order.len(), ACTIONS.len());
        let root = tempfile::tempdir().unwrap();
        let backend =
            Backend::new(root.path().into(), root.path().into(), root.path().into()).unwrap();
        let ids: Vec<_> = order.iter().map(|a| a.0.to_owned()).collect();
        backend.save_control_order(ids.clone()).unwrap();
        assert_eq!(backend.bootstrap().unwrap().config.control_order, ids);
    }
}
