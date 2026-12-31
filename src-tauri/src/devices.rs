use super::*;
use backend::DeviceDetails;
use cpui::TableColumn;
use std::collections::BTreeSet;

const FILTERS: [(&str, &str); 4] = [
    ("", "全部"),
    ("device", "已连接"),
    ("unauthorized", "待授权"),
    ("offline", "离线"),
];

#[derive(Default)]
pub(super) struct Fleet {
    filter: usize,
    connection: &'static str,
    search: String,
    pub(super) inspected: String,
    checked: BTreeSet<String>,
    preview: Option<Bitmap>,
    details: Option<DeviceDetails>,
    loading: bool,
    busy: bool,
    screenshot: String,
    logs: String,
    edit_serial: String,
    remark: String,
    remove: Vec<String>,
    migrate: String,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Start,
    Stop,
    Screen,
    Delete,
    Disconnect,
    Wifi,
}

pub(super) enum Event {
    Details(String, Result<DeviceDetails>, Result<Bitmap>),
    Batch(Vec<String>, Vec<String>, Action),
    Screenshot(Result<String>),
}

impl Device {
    fn state(&self) -> &str {
        match self.status.as_str() {
            "device" => "已连接",
            "offline" => "离线",
            "unauthorized" => "等待授权",
            "no-permissions" => "无访问权限",
            s => s,
        }
    }
    fn usb(&self) -> bool {
        self.connection == "usb"
    }
    fn matches(&self, status: &str, connection: &str, query: &str) -> bool {
        (status.is_empty() || self.status == status)
            && (connection.is_empty() || self.connection == connection)
            && (query.is_empty()
                || format!("{} {} {}", self.remark, self.model, self.serial)
                    .to_lowercase()
                    .contains(query))
    }
    fn status_badge(&self, ui: &mut Ui<'_>) {
        let badge = ui.badge(self.state());
        if self.online() {
            badge.success();
        } else if self.status != "offline" {
            badge.warning();
        }
    }
}

impl SessionInfo {
    pub(super) fn active(&self) -> bool {
        matches!(self.status, "running" | "starting")
    }
}

impl NativeApp {
    pub(super) fn update_sessions(&mut self, ui: &mut Ui<'_>, list: Vec<SessionInfo>) {
        for s in &list {
            if s.status == "error"
                && !self
                    .sessions
                    .iter()
                    .any(|old| old.pid == s.pid && old.status == "error")
            {
                ui.toast(format!("投屏失败（{}）", s.id))
                    .description(s.logs[s.logs.len().saturating_sub(5)..].join("\n"))
                    .danger()
                    .duration(Duration::from_secs(10));
            }
        }
        self.sessions = list;
    }
    pub(super) fn update_devices(&mut self, ui: &Ui<'_>, list: Vec<Device>) {
        let new_online: Vec<_> = list
            .iter()
            .filter(|d| {
                d.online()
                    && self.runtime.settings.auto_mirror
                    && !self
                        .devices
                        .iter()
                        .any(|prev| prev.serial == d.serial && prev.online())
                    && !self.mirroring(&d.serial)
            })
            .map(|d| d.serial.clone())
            .collect();
        self.devices = list;
        self.fleet
            .checked
            .retain(|id| self.devices.iter().any(|d| d.serial == *id));
        if !self
            .devices
            .iter()
            .any(|d| d.online() && Some(&d.serial) == self.selected.as_ref())
        {
            self.select_device(
                ui,
                self.devices
                    .iter()
                    .find(|d| d.online())
                    .map(|d| d.serial.clone()),
            );
        }
        if !self
            .devices
            .iter()
            .any(|d| d.serial == self.fleet.inspected)
        {
            self.inspect(
                ui,
                self.selected_serial()
                    .or_else(|| self.devices.first().map(|d| d.serial.clone()))
                    .unwrap_or_default(),
            );
        }
        if !self
            .devices
            .iter()
            .any(|d| d.online() && d.serial == self.fleet.inspected)
        {
            self.fleet.preview = None;
            self.fleet.details = None;
        }
        if self.initial && self.runtime.settings.auto_connect {
            self.auto_reconnect(ui);
        }
        if !new_online.is_empty() {
            self.run_batch(ui, Action::Start, new_online);
        }
    }

    fn inspect(&mut self, ui: &Ui<'_>, serial: String) {
        if self.fleet.inspected != serial {
            self.fleet.preview = None;
            self.fleet.details = None;
            self.fleet.loading = false;
            self.fleet.inspected = serial.clone();
        }
        if self
            .devices
            .iter()
            .any(|d| d.serial == serial && d.online())
        {
            self.select_device(ui, Some(serial));
        }
    }

    fn mirroring(&self, serial: &str) -> bool {
        self.sessions
            .iter()
            .any(|s| s.active() && s.serial == serial)
    }

    fn toggle_mirror(&mut self, ui: &Ui<'_>, serial: &str) {
        if self.mirroring(serial) {
            let ids = self
                .sessions
                .iter()
                .filter(|s| s.active() && s.serial == serial)
                .map(|s| s.id.clone())
                .collect();
            self.run_batch(ui, Action::Stop, ids);
        } else {
            self.run_batch(ui, Action::Start, vec![serial.to_owned()]);
        }
    }

    fn run_batch(&mut self, ui: &Ui<'_>, action: Action, items: Vec<String>) {
        let parallel = self.runtime.settings.concurrency.clamp(1, 16) as usize;
        let target = self.fleet.migrate.clone();
        self.fleet.busy = true;
        self.spawn(ui, move |b| {
            let mut ok = vec![];
            let mut errors = vec![];
            for group in items.chunks(parallel) {
                thread::scope(|scope| {
                    let jobs: Vec<_> = group
                        .iter()
                        .map(|id| {
                            scope.spawn(|| match action {
                                Action::Start => b.start_mirror(id),
                                Action::Stop => b.stop_mirror(id),
                                Action::Screen => b.screenshot(id).map(|_| ()),
                                Action::Delete => b.forget_device(
                                    id,
                                    (!target.is_empty()).then_some(target.as_str()),
                                ),
                                Action::Disconnect => b.disconnect(id),
                                Action::Wifi => b.enable_wireless(id).map(|_| ()),
                            })
                        })
                        .collect();
                    for (id, job) in group.iter().zip(jobs) {
                        match job
                            .join()
                            .unwrap_or_else(|_| Err("设备任务意外退出".into()))
                        {
                            Ok(()) => ok.push(id.clone()),
                            Err(e) => errors.push(format!("{id}  {e}")),
                        }
                    }
                });
            }
            UiEvent::Devices(Event::Batch(ok, errors, action))
        });
    }

    pub(super) fn device_event(&mut self, ui: &mut Ui<'_>, event: Event) {
        match event {
            Event::Details(serial, info, image) => {
                if self.fleet.inspected == serial {
                    self.fleet.loading = false;
                    if !self
                        .devices
                        .iter()
                        .any(|d| d.serial == serial && d.online())
                    {
                        return;
                    }
                    match info {
                        Ok(info) => self.fleet.details = Some(info),
                        Err(e) => self.error = Some(e),
                    }
                    match image {
                        Ok(image) => self.fleet.preview = Some(image),
                        Err(e) => self.error = Some(e),
                    }
                }
            }
            Event::Screenshot(result) => {
                self.fleet.screenshot.clear();
                self.task_event(ui, tasks::Event::Screenshot(result));
            }
            Event::Batch(ok, errors, action) => {
                self.fleet.busy = false;
                if matches!(action, Action::Start) && self.runtime.settings.float_control {
                    for id in &ok {
                        self.open_control(ui, id);
                    }
                }
                if errors.is_empty() {
                    self.notice = Some(format!("已完成 {} 项操作", ok.len()));
                } else {
                    self.error = Some(format!(
                        "{}/{} 项成功\n{}",
                        ok.len(),
                        ok.len() + errors.len(),
                        errors.join("\n")
                    ));
                }
                if matches!(action, Action::Delete) {
                    match self.backend.configuration() {
                        Ok(config) => {
                            self.runtime.config = config;
                            self.invalidate_settings();
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                self.refresh(ui);
            }
        }
    }

    pub(super) fn session_strip(&mut self, ui: &mut Ui<'_>) {
        let sessions: Vec<_> = self
            .sessions
            .iter()
            .filter(|s| s.active())
            .map(|s| s.id.clone())
            .collect();
        if sessions.is_empty() {
            return;
        }
        ui.row().w_fill().gap(8).flex_wrap().children(|ui| {
            ui.text(format!("投屏窗口 {}", sessions.len())).muted();
            for id in sessions {
                ui.text(&id).muted();
                if ui
                    .button("停止")
                    .small()
                    .danger()
                    .disabled(self.fleet.busy)
                    .clicked()
                {
                    self.run_batch(ui, Action::Stop, vec![id]);
                }
            }
        });
    }

    pub(super) fn draw_devices(&mut self, ui: &mut Ui<'_>) {
        let width = ui.window_size().0;
        let inspector = self
            .devices
            .iter()
            .find(|d| d.serial == self.fleet.inspected)
            .cloned();
        ui.row().fill().gap(if width<980.{12}else{20}).items_start().children(|ui|{
            ui.scroll().fill().gap(14).children(|ui|{
                self.device_table(ui,width);
                if !self.fleet.checked.is_empty(){self.batch_bar(ui);}
                ui.row().w_fill().gap(10).items_start().children(|ui|{
                    ui.icon(IconName::Info).size(21);
                    ui.column().w_fill().gap(5).children(|ui|{
                        ui.text("第一次连接 Android 设备？").font_semibold();
                        ui.text("在开发者选项中开启 USB 调试，连接后在手机上允许授权。无线连接需处于同一网络。").muted();
                        if ui.button("发现并连接无线设备").link().disabled(self.fleet.busy).clicked(){self.discover_connect(ui);}
                    });
                });
            });
            ui.scroll().w(if width>=1200.{312}else if width>=980.{290}else{260}).h_fill().children(|ui|{
                ui.card().w_fill().p(16).gap(12).children(|ui|{
                    if let Some(d)=inspector { self.inspector(ui,&d); }
                    else {ui.empty("设备检查器").icon(IconName::Smartphone).description("选择一台设备，查看连接状态、屏幕预览和常用控制。");}
                });
            });
        });
        self.device_dialogs(ui);
    }

    fn device_table(&mut self, ui: &mut Ui<'_>, width: f32) {
        let compact = width < 1010.;
        ui.card().w_fill().p(0).gap(0).children(|ui| {
            ui.row().w_fill().flex_wrap().gap(10).p(14).children(|ui| {
                ui.segmented(&mut self.fleet.filter)
                    .aria_label("设备状态筛选")
                    .children(|group| {
                        for (i, (status, name)) in FILTERS.iter().enumerate() {
                            let count = self
                                .devices
                                .iter()
                                .filter(|d| status.is_empty() || d.status == *status)
                                .count();
                            group.item(i, *name).badge(count);
                        }
                    });
                ui.row()
                    .w(if width > 1300. {
                        350.
                    } else {
                        (width - if width >= 980. { 416. } else { 360. }).max(340.)
                    })
                    .gap(8)
                    .children(|ui| {
                        ui.select(
                            &mut self.fleet.connection,
                            &[("", "所有连接"), ("usb", "USB"), ("wireless", "无线")],
                        )
                        .w(116)
                        .aria_label("连接方式筛选");
                        ui.text_input(&mut self.fleet.search)
                            .w_fill()
                            .clearable()
                            .placeholder("搜索设备或地址")
                            .aria_label("搜索设备");
                    });
            });
            let query = self.fleet.search.to_lowercase();
            let rows: Vec<_> = self
                .devices
                .iter()
                .filter(|d| d.matches(FILTERS[self.fleet.filter].0, self.fleet.connection, &query))
                .cloned()
                .collect();
            let mut selected = rows.iter().position(|d| d.serial == self.fleet.inspected);
            if rows.is_empty() {
                ui.column().w_fill().p(24).center().children(|ui| {
                    if self.initial && self.refreshing {
                        ui.spinner();
                        ui.text("正在检测设备…");
                    } else if self.devices.is_empty() {
                        ui.empty("连接第一台 Android 设备")
                            .icon(IconName::Smartphone)
                            .description("使用 USB 数据线连接并允许调试，或通过无线调试配对。")
                            .children(|ui| {
                                if ui.button("连接设备").primary().clicked() {
                                    self.open_connect(ui);
                                }
                            });
                    } else {
                        ui.empty("没有匹配的设备")
                            .description("试试其他状态或搜索关键词。");
                    }
                });
            } else {
                let mut columns = vec![
                    TableColumn::new("").w(44),
                    TableColumn::new("设备名称 / 标识").w_fill(),
                ];
                if !compact {
                    columns.push(TableColumn::new("连接方式").w(110));
                }
                columns.extend([
                    TableColumn::new("状态").w(104),
                    TableColumn::new("操作").w(110),
                ]);
                // CPUI 表头占一行，边框和分隔线共 3px。只让外层滚动。
                let row_height = if compact { 68. } else { 52. };
                let response = ui
                    .table(&columns, rows.len())
                    .row_height(row_height)
                    .selected(&mut selected)
                    .h((rows.len() + 1) as f32 * row_height + 3.)
                    .show(|row, index| {
                        let d = &rows[index];
                        row.cell(|ui| {
                            let mut on = self.fleet.checked.contains(&d.serial);
                            if ui
                                .checkbox(&mut on, "")
                                .aria_label(format!("选择 {}", d.label()))
                                .changed()
                            {
                                if on {
                                    self.fleet.checked.insert(d.serial.clone());
                                } else {
                                    self.fleet.checked.remove(&d.serial);
                                }
                            }
                        });
                        row.cell(|ui| {
                            ui.row().w_fill().gap(8).children(|ui| {
                                if !compact {
                                    ui.icon(IconName::Smartphone).size(26);
                                }
                                ui.column().w_fill().gap(0).children(|ui| {
                                    ui.row().w_fill().gap(3).children(|ui| {
                                        if ui
                                            .text(d.name())
                                            .font_semibold()
                                            .truncate()
                                            .tooltip(d.name())
                                            .clicked()
                                        {
                                            self.inspect(ui, d.serial.clone());
                                        }
                                        self.edit_button(ui, d);
                                    });
                                    ui.text(&d.serial)
                                        .text_size(12)
                                        .muted()
                                        .truncate()
                                        .tooltip(&d.serial);
                                    if compact {
                                        ui.text(if d.usb() { "USB" } else { "无线" })
                                            .muted()
                                            .text_size(12);
                                    }
                                });
                            });
                        });
                        if !compact {
                            row.cell(|ui| {
                                ui.column().gap(4).children(|ui| {
                                    ui.text(if d.usb() { "USB" } else { "无线" });
                                    ui.text(if d.usb() {
                                        "数据线连接"
                                    } else {
                                        "局域网连接"
                                    })
                                    .muted()
                                    .text_size(12);
                                });
                            });
                        }
                        row.cell(|ui| {
                            ui.column().gap(4).children(|ui| {
                                d.status_badge(ui);
                                if let Some(r) = self.active_recording(&d.serial) {
                                    ui.text(if r.status == "stopping" {
                                        "录屏保存中"
                                    } else {
                                        "正在录屏"
                                    })
                                    .text_size(12);
                                } else if self.mirroring(&d.serial) {
                                    ui.text("投屏运行中").muted().text_size(12);
                                }
                            });
                        });
                        row.cell(|ui| {
                            if d.online() {
                                if ui
                                    .button(if self.mirroring(&d.serial) {
                                        "停止投屏"
                                    } else {
                                        "投屏"
                                    })
                                    .disabled(self.fleet.busy)
                                    .clicked()
                                {
                                    self.toggle_mirror(ui, &d.serial);
                                }
                            } else if !d.usb() && d.status == "offline" {
                                if ui.button("重试").clicked() {
                                    self.reconnect(ui, d.serial.clone());
                                }
                            } else if ui
                                .button(if d.status == "offline" {
                                    "查看"
                                } else {
                                    "授权指引"
                                })
                                .clicked()
                            {
                                self.inspect(ui, d.serial.clone());
                            }
                        });
                    });
                if response.changed() {
                    if let Some(i) = selected {
                        self.inspect(ui, rows[i].serial.clone());
                    }
                }
            }
            ui.row()
                .w_fill()
                .bg_muted()
                .px(14)
                .py(8)
                .gap(10)
                .children(|ui| {
                    let count = rows
                        .iter()
                        .filter(|d| self.fleet.checked.contains(&d.serial))
                        .count();
                    let mut all = !rows.is_empty() && count == rows.len();
                    if ui
                        .checkbox(&mut all, "全选")
                        .indeterminate(count > 0 && count != rows.len())
                        .disabled(rows.is_empty())
                        .changed()
                    {
                        for d in &rows {
                            if all {
                                self.fleet.checked.insert(d.serial.clone());
                            } else {
                                self.fleet.checked.remove(&d.serial);
                            }
                        }
                    }
                    ui.text(format!("设备列表 {} / {}", rows.len(), self.devices.len()))
                        .text_size(12)
                        .muted();
                    ui.spacer();
                    ui.text("每 3 秒检测连接状态").muted().text_size(12);
                });
        });
    }

    fn batch_bar(&mut self, ui: &mut Ui<'_>) {
        let selected: Vec<_> = self
            .devices
            .iter()
            .filter(|d| self.fleet.checked.contains(&d.serial))
            .collect();
        let online: Vec<_> = selected
            .iter()
            .filter(|d| d.online())
            .map(|d| d.serial.clone())
            .collect();
        let count = selected.len();
        let offline = selected.iter().all(|d| d.status == "offline");
        ui.row().w_fill().flex_wrap().gap(6).children(|ui| {
            ui.text(format!("已选 {count} 台，{} 台可操作", online.len()));
            for name in ["投屏", "截图", "安装 APK", "推送文件"] {
                if ui
                    .button(name)
                    .small()
                    .disabled(online.is_empty() || self.fleet.busy)
                    .clicked()
                {
                    match name {
                        "投屏" => self.run_batch(ui, Action::Start, online.clone()),
                        "截图" => self.run_batch(ui, Action::Screen, online.clone()),
                        _ => self.pick_sources(ui, online.clone(), name == "安装 APK"),
                    }
                    self.fleet.checked.clear();
                }
            }
            if ui
                .button("删除历史")
                .small()
                .danger()
                .disabled(!offline || self.fleet.busy)
                .clicked()
            {
                self.fleet.remove = self.fleet.checked.iter().cloned().collect();
                self.fleet.migrate.clear();
                ui.open_dialog("confirm-delete");
            }
            if ui.button("取消选择").small().ghost().clicked() {
                self.fleet.checked.clear();
            }
        });
    }

    fn edit_button(&mut self, ui: &mut Ui<'_>, d: &Device) {
        if ui
            .button("修改设备备注")
            .small()
            .ghost()
            .icon(IconName::Edit)
            .icon_only()
            .tooltip("修改设备备注")
            .clicked()
        {
            self.fleet.edit_serial = d.serial.clone();
            self.fleet.remark = d.remark.clone();
            ui.open_dialog("remark");
        }
    }

    fn inspector(&mut self, ui: &mut Ui<'_>, d: &Device) {
        let serial = &d.serial;
        ui.row().w_fill().gap(4).children(|ui| {
            ui.heading(d.name()).truncate().tooltip(d.name());
            self.edit_button(ui, d);
            ui.spacer();
            d.status_badge(ui);
        });
        ui.text(format!(
            "{} / {}",
            d.model,
            if d.usb() {
                "USB 连接"
            } else {
                "无线连接"
            }
        ))
        .muted()
        .text_size(12);
        ui.separator();
        if d.online() {
            ui.column()
                .w_fill()
                .bg_muted()
                .rounded(7)
                .center()
                .gap(8)
                .h(if self.fleet.preview.is_some() {
                    260
                } else {
                    156
                })
                .children(|ui| {
                    if let Some(p) = &self.fleet.preview {
                        let (w, h) = p.size();
                        let scale = (208. / w as f32).min(242. / h as f32);
                        ui.image(p)
                            .size(w as f32 * scale, h as f32 * scale)
                            .alt("设备屏幕截图预览");
                    } else if self.fleet.loading {
                        ui.spinner();
                        ui.text("正在获取屏幕…");
                    } else {
                        ui.icon(IconName::Smartphone).size(40);
                        ui.text("查看当前设备画面").muted();
                    }
                });
            if ui
                .button(if self.fleet.preview.is_some() {
                    "刷新截图预览"
                } else {
                    "获取屏幕预览"
                })
                .link()
                .w_fill()
                .loading(self.fleet.loading)
                .clicked()
            {
                self.fleet.loading = true;
                let serial = serial.clone();
                self.spawn(ui, move |b| {
                    let (info, image) = thread::scope(|scope| {
                        let task = scope.spawn(|| b.device_details(&serial));
                        let image = b
                            .preview_device(&serial)
                            .and_then(|png| Bitmap::from_png(&png).map_err(|e| e.to_string()));
                        (
                            task.join()
                                .unwrap_or_else(|_| Err("无法读取设备属性".into())),
                            image,
                        )
                    });
                    UiEvent::Devices(Event::Details(serial, info, image))
                });
            }
        } else {
            let (title, help) = match d.status.as_str() {
                "unauthorized" => (
                    "请在手机上允许调试",
                    "解锁手机，勾选始终允许此计算机，再点击允许。完成后会自动更新。",
                ),
                "offline" => (
                    "设备当前离线",
                    "检查数据线或无线调试状态后重新连接，设备配置会继续保留。",
                ),
                _ => (
                    "设备访问受限",
                    "检查系统的 USB 访问权限与手机调试设置后刷新设备。",
                ),
            };
            ui.alert(help).title(title).warning();
            if !d.usb() && d.status == "offline" {
                if ui.button("重新连接").clicked() {
                    self.reconnect(ui, serial.clone());
                }
            } else if ui.button("检查授权状态").clicked() {
                self.refresh(ui);
            }
        }
        if ui
            .button(if self.mirroring(serial) {
                "停止投屏"
            } else {
                "开始投屏"
            })
            .primary()
            .w_fill()
            .disabled(!d.online() || self.fleet.busy)
            .clicked()
        {
            self.toggle_mirror(ui, serial);
        }
        ui.row().w_fill().gap(8).children(|ui| {
            let recording = self.active_recording(serial).map(|r| r.status);
            let label = match recording {
                Some("stopping") => "正在保存…",
                Some(_) => "停止录屏",
                None => "开始录屏",
            };
            let mut button = ui
                .button(label)
                .w_fill()
                .disabled((!d.online() && recording.is_none()) || self.recording_busy(serial));
            if recording.is_some() {
                button = button.danger();
            }
            if button.clicked() {
                self.toggle_recording(ui, serial.clone());
            }
            if ui
                .button("截图")
                .w_fill()
                .disabled(!d.online() || !self.fleet.screenshot.is_empty())
                .loading(self.fleet.screenshot == *serial)
                .clicked()
            {
                self.fleet.screenshot = serial.clone();
                let serial = serial.clone();
                self.spawn(ui, move |b| {
                    UiEvent::Devices(Event::Screenshot(b.screenshot(&serial)))
                });
            }
        });
        if ui
            .button("浮动控制栏")
            .w_fill()
            .disabled(!d.online())
            .clicked()
        {
            self.open_control(ui, serial);
        }
        ui.text("投屏将在独立窗口打开。预览为截图，录屏停止后请等待保存完成。")
            .muted()
            .text_size(12);
        ui.separator();
        ui.row().w_fill().children(|ui| {
            ui.text("设备属性").font_semibold();
            ui.spacer();
            if ui.button("配置").link().clicked() {
                self.configure(serial.clone(), None);
            }
        });
        ui.description_list().children(|list| {
            list.item("序列号 / 地址").text(serial);
            list.item("连接方式")
                .text(if d.usb() { "USB" } else { "无线调试" });
            if let Some(info) = &self.fleet.details {
                list.item("系统")
                    .text(format!("Android {}", info.android_version));
                list.item("制造商").text(&info.manufacturer);
                list.item("电量").text(format!("{}%", info.battery));
                list.item("物理序列号").text(&info.physical_serial);
            }
        });
        ui.row().w_fill().gap(6).children(|ui| {
            for (page, label) in [
                (Page::Apps, "应用"),
                (Page::Files, "文件"),
                (Page::Terminal, "终端"),
            ] {
                if ui.button(label).w_fill().disabled(!d.online()).clicked() {
                    self.select_device(ui, Some(serial.clone()));
                    self.navigate(ui, page);
                }
            }
        });
        ui.separator();
        ui.collapsible("更多设备控制")
            .children(|ui| self.control_bar(ui, serial, false));
        ui.row().w_fill().flex_wrap().gap(5).children(|ui| {
            if ui.button("投屏／录屏日志").small().link().clicked() {
                self.fleet.logs = serial.clone();
                ui.open_dialog("logs");
            }
            if d.online()
                && d.usb()
                && ui
                    .button("切换无线连接")
                    .small()
                    .link()
                    .disabled(self.fleet.busy)
                    .clicked()
            {
                self.run_batch(ui, Action::Wifi, vec![serial.clone()]);
            }
            if !d.usb()
                && d.status != "offline"
                && ui
                    .button("断开连接")
                    .small()
                    .danger()
                    .disabled(self.fleet.busy)
                    .clicked()
            {
                self.run_batch(ui, Action::Disconnect, vec![serial.clone()]);
            }
            if d.status == "offline" && ui.button("删除历史／迁移配置").small().danger().clicked()
            {
                self.fleet.remove = vec![serial.clone()];
                self.fleet.migrate.clear();
                ui.open_dialog("migration");
            }
        });
    }

    fn device_dialogs(&mut self, ui: &mut Ui<'_>) {
        ui.dialog("remark").title("设备备注").children(|ui| {
            let input = ui
                .text_input(&mut self.fleet.remark)
                .w_fill()
                .aria_label("输入设备备注")
                .placeholder("输入设备备注")
                .response();
            ui.focus_on_open(&input);
            let invalid = self.fleet.remark.chars().count() > 100;
            if invalid {
                ui.alert("最多 100 字").danger();
            }
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("remark");
                }
                if ui.button("保存").primary().disabled(invalid).clicked()
                    || (!invalid && ui.key_pressed_on(&input, cpui::Key::Enter))
                {
                    match self
                        .backend
                        .set_remark(&self.fleet.edit_serial, self.fleet.remark.clone())
                    {
                        Ok(()) => {
                            ui.close_dialog("remark");
                            self.refresh(ui);
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            });
        });
        ui.dialog("logs").title("投屏／录屏日志").children(|ui| {
            let mut lines = Vec::new();
            for s in self.sessions.iter().filter(|s| s.serial == self.fleet.logs) {
                lines.push(format!("{} · {}\n{}", s.id, s.status, s.logs.join("\n")));
            }
            for r in self
                .recordings
                .iter()
                .filter(|r| r.serial == self.fleet.logs)
            {
                lines.push(format!(
                    "{} · {}\n{}\n{}\n{}",
                    r.id,
                    r.status,
                    r.path,
                    r.error.as_deref().unwrap_or_default(),
                    r.logs.join("\n")
                ));
            }
            if lines.is_empty() {
                ui.empty("尚无日志");
            } else {
                ui.textarea(&mut lines.join("\n\n"))
                    .multiline(14)
                    .w_fill()
                    .read_only();
            }
        });
        ui.dialog("migration").title("删除历史设备").children(|ui| {
            ui.text("可以将独立配置迁移到另一条设备记录，例如同一手机的新无线地址。");
            let mut options = vec![(String::new(), "不迁移，直接删除".to_owned())];
            options.extend(
                self.devices
                    .iter()
                    .filter(|d| !self.fleet.remove.contains(&d.serial))
                    .map(|d| (d.serial.clone(), d.label())),
            );
            ui.select(&mut self.fleet.migrate, &options)
                .w_fill()
                .aria_label("迁移目标");
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("migration");
                }
                if ui.button("确认删除").danger().clicked() {
                    ui.close_dialog("migration");
                    ui.open_dialog("confirm-delete");
                }
            });
        });
        let msg = if self.fleet.migrate.is_empty() {
            format!(
                "删除 {} 台离线设备的历史及其独立配置？",
                self.fleet.remove.len()
            )
        } else {
            format!(
                "将配置合并到 {} 并删除旧记录？重名项以旧设备配置为准。",
                self.fleet.migrate
            )
        };
        if ui
            .alert_dialog("confirm-delete", "删除历史设备")
            .description(msg)
            .cancel("取消")
            .confirm("确认删除")
            .danger()
            .confirmed()
        {
            self.flush_settings();
            let ids = std::mem::take(&mut self.fleet.remove);
            self.run_batch(ui, Action::Delete, ids);
            self.fleet.checked.clear();
        }
    }
}
