use super::*;
use backend::{AndroidApp, LaunchRequest, Profile};
use cpui::TableColumn;

#[derive(Default)]
pub(super) struct Apps {
    pub(super) items: Vec<AndroidApp>,
    search: String,
    scroll: f32,
    pub(super) loaded: bool,
    pub(super) pending: Option<Arc<()>>,
    launching: Option<String>,
    edit_key: String,
    json: String,
    invalid: Option<String>,
}

pub(super) enum Event {
    Loaded(Arc<()>, Result<Vec<AndroidApp>>),
    Launched(String, bool, Result<()>),
}

impl AndroidApp {
    fn key(&self) -> String {
        format!("{}@{}", self.package, self.user)
    }
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || format!("{} {} {}", self.label, self.package, self.user)
                .to_lowercase()
                .contains(query)
    }
}

impl NativeApp {
    pub(super) fn load_apps(&mut self, ui: &Ui<'_>) {
        let Some(serial) = self.selected_serial() else {
            return;
        };
        let token = Arc::new(());
        self.apps.pending = Some(token.clone());
        self.spawn(ui, move |b| {
            UiEvent::Apps(Event::Loaded(token, b.list_apps(&serial)))
        });
    }

    pub(super) fn app_event(&mut self, ui: &mut Ui<'_>, event: Event) {
        match event {
            Event::Loaded(token, result) => {
                if !self
                    .apps
                    .pending
                    .as_ref()
                    .is_some_and(|t| Arc::ptr_eq(t, &token))
                {
                    return;
                }
                self.apps.pending = None;
                match result {
                    Ok(list) => {
                        self.apps.items = list;
                        self.apps.loaded = true;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Event::Launched(serial, window, result) => {
                if self.selected.as_ref() == Some(&serial) {
                    self.apps.launching = None;
                }
                match result {
                    Ok(()) => {
                        if window && self.runtime.settings.float_control {
                            self.open_control(ui, &serial);
                        }
                        self.refresh(ui);
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
    }

    fn save_app(&mut self, serial: &str, key: &str, profile: Profile) -> Result<()> {
        self.flush_settings();
        self.runtime = self.backend.save_profile(serial, Some(key), profile)?;
        self.invalidate_settings();
        Ok(())
    }

    pub(super) fn draw_apps(&mut self, ui: &mut Ui<'_>) {
        let serial = self.selected_serial().unwrap_or_default();
        let compact = ui.window_size().0 < 970.;
        ui.card().fill().p(16).gap(10).children(|ui| {
            ui.heading("设备应用");
            ui.text("在手机打开应用，或使用独立 scrcpy 窗口。应用设置优先于设备设置。")
                .muted();
            ui.row().w_fill().gap(10).children(|ui| {
                ui.text_input(&mut self.apps.search)
                    .w(345)
                    .clearable()
                    .aria_label("搜索应用")
                    .placeholder("搜索应用名称、包名或用户");
                ui.spacer();
                let install = ui.button("安装 APK").disabled(serial.is_empty()).response();
                self.tasks.install_button = install.rect();
                if install.clicked() {
                    self.pick_sources(ui, vec![serial.clone()], true);
                }
                if ui
                    .button("刷新应用")
                    .loading(self.apps.pending.is_some())
                    .disabled(serial.is_empty())
                    .clicked()
                {
                    self.load_apps(ui);
                }
            });
            let query = self.apps.search.to_lowercase();
            let indices: Vec<_> = self
                .apps
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, a)| a.matches(&query).then_some(i))
                .collect();
            if indices.is_empty() {
                ui.column().fill().center().children(|ui| {
                    if !self.apps.loaded && self.apps.pending.is_some() {
                        ui.spinner();
                        ui.text("正在读取应用…");
                    } else {
                        ui.empty(if serial.is_empty() {
                            "请选择已连接设备"
                        } else {
                            "没有匹配的应用"
                        });
                    }
                });
                return;
            }
            let mut cols = vec![TableColumn::new("应用").w_fill()];
            if !compact {
                cols.push(TableColumn::new("包名").w_fill());
            }
            cols.extend([
                TableColumn::new("用户").w(62),
                TableColumn::new("独立窗口方向").w(126),
                TableColumn::new("操作").w(334),
            ]);
            let table = ui
                .table(&cols, indices.len())
                .row_height(72)
                .h_fill()
                .show(|row, i| {
                    let a = self.apps.items[indices[i]].clone();
                    let key = a.key();
                    let profile = self
                        .runtime
                        .config
                        .app_profiles
                        .get(&format!("{serial}/{key}"))
                        .cloned();
                    let mut landscape = profile
                        .as_ref()
                        .and_then(|p| p.get("scrcpyOptions"))
                        .and_then(|s| s.get("--new-display"))
                        .and_then(|v| v.as_str())
                        .is_some_and(|v| v.starts_with("1920x1080"));
                    row.cell(|ui| {
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.text(&a.label).truncate().tooltip(&a.label);
                            if compact {
                                ui.text(&a.package).muted().truncate().tooltip(&a.package);
                            }
                        });
                    });
                    if !compact {
                        row.text(&a.package).truncate().tooltip(&a.package);
                    }
                    row.text(a.user);
                    row.cell(|ui| {
                        if ui
                            .switch(&mut landscape, "横屏")
                            .aria_label(format!("{} 独立窗口横屏", a.label))
                            .changed()
                        {
                            let mut p = profile.unwrap_or_default();
                            let options =
                                p.entry("scrcpyOptions").or_insert(serde_json::Value::Null);
                            options["--new-display"] =
                                if landscape { "1920x1080" } else { "1080x1920" }.into();
                            if let Err(e) = self.save_app(&serial, &key, p) {
                                self.error = Some(e);
                            }
                        }
                    });
                    row.cell(|ui| {
                        ui.row().gap(6).children(|ui| {
                            for (label, new_display) in [("在手机打开", false), ("独立窗口", true)]
                            {
                                let mut button = ui
                                    .button(label)
                                    .small()
                                    .disabled(self.apps.launching.is_some());
                                if new_display {
                                    button = button
                                        .primary()
                                        .loading(self.apps.launching.as_ref() == Some(&key));
                                }
                                if button.clicked() {
                                    self.apps.launching = Some(key.clone());
                                    let request = LaunchRequest {
                                        serial: serial.clone(),
                                        package: a.package.clone(),
                                        user: a.user,
                                        activity: a.activity.clone(),
                                        new_display,
                                        landscape,
                                    };
                                    self.spawn(ui, move |b| {
                                        UiEvent::Apps(Event::Launched(
                                            request.serial.clone(),
                                            new_display,
                                            b.launch_app(request),
                                        ))
                                    });
                                }
                            }
                            if ui.button("设置").small().clicked() {
                                self.configure(serial.clone(), Some(key.clone()));
                            }
                            if ui.button("JSON").small().ghost().clicked() {
                                let profile = self
                                    .runtime
                                    .config
                                    .app_profiles
                                    .get(&format!("{serial}/{key}"))
                                    .cloned()
                                    .unwrap_or_default();
                                self.apps.edit_key = key;
                                self.apps.json =
                                    serde_json::to_string_pretty(&profile).expect("JSON profile");
                                self.apps.invalid = None;
                                ui.open_dialog("app-json");
                            }
                        });
                    });
                });
            remember_scroll(ui, table.response(), &mut self.apps.scroll);
        });
        if self.apps.edit_key.is_empty() {
            ui.close_dialog("app-json");
            return;
        }
        ui.dialog("app-json").title("应用独立配置").children(|ui| {
            ui.text(format!("{} · 仅覆盖当前应用的设置", self.apps.edit_key))
                .muted();
            ui.textarea(&mut self.apps.json)
                .w_fill()
                .multiline(12)
                .aria_label("应用独立配置 JSON");
            if let Some(e) = &self.apps.invalid {
                ui.alert(e).danger();
            }
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("app-json");
                }
                if ui.button("保存配置").primary().clicked() {
                    match serde_json::from_str(&self.apps.json)
                        .map_err(|e| e.to_string())
                        .and_then(|p| self.save_app(&serial, &self.apps.edit_key.clone(), p))
                    {
                        Ok(()) => {
                            ui.close_dialog("app-json");
                            self.notice = Some("配置已保存".into());
                        }
                        Err(e) => self.apps.invalid = Some(e),
                    }
                }
            });
        });
    }
}
