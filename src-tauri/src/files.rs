use super::*;
use backend::{FileEntry, FileRequest, TransferRequest};
use cpui::{FileDialog, FileDialogOutcome, Sort, TableColumn};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct FileBrowser {
    serial: String,
    epoch: u64,
    history: Vec<String>,
    position: usize,
    address: String,
    entries: Vec<FileEntry>,
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    search: String,
    sort: Option<Sort>,
    scroll: f32,
    loading: bool,
    listed_path: Option<String>,
    busy: bool,
    error: Option<String>,
    clipboard: Option<(bool, Vec<String>)>,
    overwrite: bool,
    picker: Option<TransferRequest>,
    prompt: Option<Prompt>,
    editor: Option<Editor>,
    confirm: Option<Confirm>,
}

struct Prompt {
    action: &'static str,
    source: String,
    value: String,
}

struct Editor {
    path: String,
    original: String,
    content: String,
    error: Option<String>,
}

enum Confirm {
    Delete(Vec<String>),
    Overwrite(TransferRequest),
    Save,
}

pub(super) enum Event {
    Listed(u64, Result<Vec<FileEntry>>),
    Changed(u64, bool, Result<()>),
    Text(u64, String, Result<String>),
    Saved(u64, Result<()>),
    Preview(u64, Result<String>),
    Paths(Result<()>),
}

fn child_path(parent: &str, name: &str) -> Result<String> {
    if matches!(name, "" | "." | "..") || name.contains(['/', '\0']) {
        return Err("文件名不能为空或包含 /，也不能是 . 或 ..".into());
    }
    Ok(format!("{}/{}", parent.trim_end_matches('/'), name))
}

fn size_text(entry: &FileEntry) -> String {
    match entry.size {
        _ if entry.kind == "directory" => "—".into(),
        n @ 0..=1023 => format!("{n} B"),
        n @ 1024..=1_048_575 => format!("{:.1} KiB", n as f64 / 1024.0),
        n => format!("{:.1} MiB", n as f64 / 1_048_576.0),
    }
}

impl FileBrowser {
    #[cfg(test)]
    pub(super) fn fixture_files(&mut self, serial: &str) {
        *self = Self {
            serial: serial.into(),
            epoch: self.epoch + 1,
            ..Default::default()
        };
        self.navigate("/sdcard").unwrap();
        self.listed_path = Some(self.path().to_owned());
        for (name, kind, size) in [("Download", "directory", 0), ("notes.txt", "file", 1024)] {
            self.entries.push(FileEntry {
                name: name.into(),
                path: format!("/sdcard/{name}"),
                kind: kind.into(),
                size,
                modified: 1793750400,
            });
        }
        self.filter();
    }

    pub(super) fn needs_load(&self) -> bool {
        !self.loading && self.listed_path.is_none()
    }

    fn path(&self) -> &str {
        self.history
            .get(self.position)
            .map_or("/sdcard", String::as_str)
    }

    fn navigate(&mut self, target: &str) -> Result<()> {
        if !target.starts_with('/') {
            return Err("请输入设备绝对路径".into());
        }
        let path = target.trim_end_matches('/');
        let path = if path.is_empty() { "/" } else { path };
        if self.history.is_empty() || path != self.path() {
            self.history.truncate(self.position + 1);
            self.history.push(path.to_owned());
            self.position = self.history.len() - 1;
        }
        self.address = path.to_owned();
        Ok(())
    }

    fn selected_paths(&self) -> Vec<String> {
        self.selected
            .iter()
            .map(|&row| self.entries[self.visible[row]].path.clone())
            .collect()
    }

    fn filter(&mut self) {
        let selected: BTreeSet<_> = self.selected.iter().map(|&row| self.visible[row]).collect();
        let query = self.search.to_lowercase();
        let entries = &self.entries;
        self.visible = (0..entries.len())
            .filter(|&i| query.is_empty() || entries[i].name.to_lowercase().contains(&query))
            .collect();
        if let Some(sort) = self.sort {
            self.visible.sort_by(|&i, &j| {
                let (a, b) = (&entries[i], &entries[j]);
                sort.order(match sort.column {
                    2 => a.size.cmp(&b.size),
                    3 => a.modified.cmp(&b.modified),
                    _ => a.name.cmp(&b.name),
                })
            });
        }
        self.selected = self
            .visible
            .iter()
            .enumerate()
            .filter_map(|(row, i)| selected.contains(i).then_some(row))
            .collect();
    }

    fn ask(&mut self, ui: &mut Ui<'_>, action: &'static str, entry: Option<&FileEntry>) {
        self.prompt = Some(Prompt {
            action,
            source: entry.map_or_else(String::new, |e| e.path.clone()),
            value: if action == "move" {
                self.path().to_owned()
            } else {
                entry.map_or_else(String::new, |e| e.name.clone())
            },
        });
        ui.open_dialog("file-name");
    }

    fn confirm(&mut self, ui: &mut Ui<'_>, action: Confirm) {
        self.confirm = Some(action);
        ui.open_dialog("file-confirm");
    }

    fn pick(&mut self, ui: &mut Ui<'_>, sources: Vec<String>, dialog: FileDialog) {
        let upload = sources.is_empty();
        self.picker = Some(TransferRequest {
            serial: self.serial.clone(),
            direction: if upload { "upload" } else { "download" }.into(),
            sources,
            destination: if upload {
                self.path().into()
            } else {
                String::new()
            },
            overwrite: self.overwrite,
        });
        ui.show_file_dialog("file-transfer", dialog);
    }
}

impl NativeApp {
    pub(super) fn reset_files(&mut self) {
        self.files = FileBrowser {
            epoch: self.files.epoch + 1,
            ..Default::default()
        };
    }

    pub(super) fn load_files(&mut self, ui: &Ui<'_>) {
        let Some(serial) = self.selected_serial() else {
            self.reset_files();
            return;
        };
        if self.files.serial != serial {
            self.reset_files();
            self.files.serial = serial.clone();
            let start = self
                .runtime
                .config
                .recent_paths
                .get(&serial)
                .and_then(|v| v.first())
                .map_or("/sdcard", String::as_str);
            if let Err(error) = self.files.navigate(start) {
                self.error = Some(error);
                self.files.address = self.files.path().to_owned();
            }
        }
        let files = &mut self.files;
        if files.busy {
            return;
        }
        files.epoch += 1;
        let epoch = files.epoch;
        files.loading = true;
        files.error = None;
        let path = files.path().to_owned();
        if files.listed_path.as_ref() != Some(&path) {
            files.listed_path = None;
            files.scroll = 0.;
            files.entries.clear();
            files.visible.clear();
            files.selected.clear();
        }
        self.spawn(ui, move |backend| {
            UiEvent::Files(Event::Listed(epoch, backend.list_files(&serial, &path)))
        });
    }

    fn remember_path(&self, ui: &Ui<'_>, path: String, favorite: Option<bool>) {
        let serial = self.files.serial.clone();
        self.spawn(ui, move |backend| {
            UiEvent::Files(Event::Paths(backend.save_paths(&serial, &path, favorite)))
        });
    }

    pub(super) fn file_event(&mut self, ui: &mut Ui<'_>, event: Event) {
        let files = &mut self.files;
        match event {
            Event::Listed(epoch, result) if epoch == files.epoch => {
                files.loading = false;
                match result {
                    Ok(entries) => {
                        files.selected.clear();
                        files.entries = entries;
                        files.filter();
                        let path = files.path().to_owned();
                        files.listed_path = Some(path.clone());
                        if !files.entries.is_empty()
                            && self
                                .runtime
                                .config
                                .recent_paths
                                .get(&files.serial)
                                .and_then(|v| v.first())
                                != Some(&path)
                        {
                            self.remember_path(ui, path, None);
                        }
                    }
                    Err(error) if files.listed_path.is_some() => self.error = Some(error),
                    Err(error) => files.error = Some(error),
                }
            }
            Event::Changed(epoch, clear, result) if epoch == files.epoch => {
                files.busy = false;
                match result {
                    Ok(()) if clear => files.clipboard = None,
                    Err(error) => self.error = Some(error),
                    _ => {}
                }
                // A batch can fail after changing some of the files.
                self.load_files(ui);
            }
            Event::Text(epoch, path, result) if epoch == files.epoch => {
                files.busy = false;
                match result {
                    Ok(content) if self.page == Page::Files => {
                        files.editor = Some(Editor {
                            path,
                            original: content.clone(),
                            content,
                            error: None,
                        });
                        ui.open_dialog("file-editor");
                    }
                    Ok(_) => {}
                    Err(error) => self.error = Some(error),
                }
            }
            Event::Saved(epoch, result) if epoch == files.epoch => {
                files.busy = false;
                match result {
                    Ok(()) => {
                        files.editor = None;
                        ui.close_dialog("file-editor");
                        self.load_files(ui);
                    }
                    Err(error) => {
                        if let Some(editor) = &mut files.editor {
                            editor.error = Some(error);
                        } else {
                            self.error = Some(error);
                        }
                    }
                }
            }
            Event::Preview(epoch, result) if epoch == files.epoch => {
                files.busy = false;
                if self.page == Page::Files {
                    if let Err(error) = result.and_then(|path| open_path(&path)) {
                        self.error = Some(error);
                    }
                }
            }
            Event::Paths(result) => match result.and_then(|_| self.backend.configuration()) {
                Ok(config) => {
                    self.runtime.config.recent_paths = config.recent_paths;
                    self.runtime.config.favorites = config.favorites;
                }
                Err(error) => self.error = Some(error),
            },
            _ => {}
        }
    }

    fn file_action(
        &mut self,
        ui: &Ui<'_>,
        action: &str,
        paths: Vec<String>,
        target: Option<String>,
        clear_cut: bool,
    ) {
        let request = FileRequest {
            serial: self.files.serial.clone(),
            action: action.into(),
            paths,
            target,
        };
        let epoch = self.files.epoch;
        self.files.busy = true;
        self.spawn(ui, move |backend| {
            UiEvent::Files(Event::Changed(
                epoch,
                clear_cut,
                backend.file_action(request),
            ))
        });
    }

    fn file_address(&mut self, ui: &mut Ui<'_>) {
        let files = &mut self.files;
        let mut target = None;
        let mut refresh = false;
        let path = files.path().to_owned();
        let config = &self.runtime.config;
        let favorites = config.favorites.get(&files.serial);
        ui.row().w_fill().gap(6).children(|ui| {
            if ui
                .button("后退")
                .icon(IconName::ArrowLeft)
                .icon_only()
                .tooltip("后退")
                .disabled(files.position == 0)
                .clicked()
            {
                files.position -= 1;
                target = Some(files.path().to_owned());
            }
            if ui
                .button("前进")
                .icon(IconName::ArrowRight)
                .icon_only()
                .tooltip("前进")
                .disabled(files.position + 1 >= files.history.len())
                .clicked()
            {
                files.position += 1;
                target = Some(files.path().to_owned());
            }
            if ui.button("上级").disabled(path == "/").clicked() {
                let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
                target = Some(if parent.is_empty() {
                    "/".to_owned()
                } else {
                    parent.to_owned()
                });
            }
            let enter = ui
                .text_input(&mut files.address)
                .aria_label("设备目录")
                .w_fill()
                .submitted();
            refresh = ui
                .button("刷新目录")
                .icon(IconName::Refresh)
                .icon_only()
                .tooltip("刷新当前目录")
                .loading(files.loading)
                .clicked();
            if ui.button("打开").clicked() || enter {
                target = Some(files.address.clone());
            }
            let trigger = ui
                .button("收藏／最近")
                .icon_end(IconName::ChevronDown)
                .response();
            ui.dropdown_menu(&trigger).children(|ui| {
                for (label, paths) in [
                    ("收藏", favorites),
                    ("最近访问", config.recent_paths.get(&files.serial)),
                ] {
                    ui.menu_label(label);
                    for saved in paths.into_iter().flatten() {
                        if ui.menu_item(saved).clicked() {
                            target = Some(saved.clone());
                        }
                    }
                }
            });
        });
        let saved = favorites.is_some_and(|v| v.contains(&path));
        let mut toggle = false;
        ui.row().w_fill().gap(8).children(|ui| {
            ui.breadcrumb().children(|bar| {
                if bar.item("根目录").clicked() {
                    target = Some("/".to_owned());
                }
                let mut parts = path.split('/').filter(|name| !name.is_empty()).peekable();
                let mut prefix = String::new();
                while let Some(name) = parts.next() {
                    prefix.push('/');
                    prefix.push_str(name);
                    if parts.peek().is_none() {
                        bar.current(name);
                    } else if bar.item(name).clicked() {
                        target = Some(prefix.clone());
                    }
                }
            });
            toggle = ui
                .button(if saved {
                    "取消目录收藏"
                } else {
                    "收藏此目录"
                })
                .small()
                .link()
                .clicked();
            if files.busy {
                ui.spinner();
            }
        });
        if toggle {
            self.remember_path(ui, path, Some(!saved));
        }
        if refresh {
            self.load_files(ui);
        } else if let Some(target) = target {
            match self.files.navigate(&target) {
                Ok(()) => self.load_files(ui),
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn file_toolbar(&mut self, ui: &mut Ui<'_>) {
        let files = &mut self.files;
        let empty = files.selected.is_empty();
        let mut paste = false;
        let narrow = ui.window_size().0 < 900.;
        ui.row().w_fill().flex_wrap().gap(5).children(|ui| {
            let mut all = !empty && files.selected.len() == files.visible.len();
            let some = !empty && !all;
            if ui
                .checkbox(&mut all, "")
                .aria_label("全选文件")
                .indeterminate(some)
                .disabled(files.visible.is_empty())
                .changed()
            {
                files.selected.clear();
                if all {
                    files.selected.extend(0..files.visible.len());
                }
            }
            for (action, label) in [("mkdir", "新建目录"), ("create", "新建文件")] {
                if ui.button(label).small().clicked() {
                    files.ask(ui, action, None);
                }
            }
            let trigger = ui
                .button("上传")
                .small()
                .icon_end(IconName::ChevronDown)
                .response();
            ui.dropdown_menu(&trigger).children(|ui| {
                if ui.menu_item("选择文件").clicked() {
                    files.pick(ui, vec![], FileDialog::open_files());
                }
                if ui.menu_item("选择目录").clicked() {
                    files.pick(ui, vec![], FileDialog::open_folder());
                }
            });
            if ui.button("下载").small().disabled(empty).clicked() {
                files.pick(ui, files.selected_paths(), FileDialog::open_folder());
            }
            for (cut, label) in [(false, "复制"), (true, "剪切")] {
                if ui.button(label).small().disabled(empty).clicked() {
                    files.clipboard = Some((cut, files.selected_paths()));
                    self.notice = Some(format!("已{label}，可进入目标目录后粘贴"));
                }
            }
            paste = ui
                .button("粘贴")
                .small()
                .disabled(files.clipboard.is_none())
                .clicked();
            if ui.button("删除").small().danger().disabled(empty).clicked() {
                files.confirm(ui, Confirm::Delete(files.selected_paths()));
            }
            ui.checkbox(&mut files.overwrite, "传输时允许覆盖");
            ui.spacer();
            if ui
                .text_input(&mut files.search)
                .w(if narrow { 112 } else { 174 })
                .placeholder("筛选当前目录")
                .aria_label("筛选文件")
                .clearable()
                .changed()
            {
                files.filter();
            }
        });
        if paste {
            if let Some((cut, paths)) = files.clipboard.clone() {
                let dest = files.path().to_owned();
                self.file_action(
                    ui,
                    if cut { "move" } else { "copy" },
                    paths,
                    Some(dest),
                    cut,
                );
            }
        }
    }

    fn file_table(&mut self, ui: &mut Ui<'_>) {
        let files = &mut self.files;
        let favorites = self.runtime.config.favorites.get(&files.serial);
        let columns = [
            TableColumn::new("").w(42),
            TableColumn::new("名称").sortable().w_fill(),
            TableColumn::new("大小").sortable().w(105),
            TableColumn::new("修改时间").sortable().w(184),
            TableColumn::new("操作").w(158),
        ];
        let mut check = None;
        let mut action = None;
        let mut selected = files.selected.clone();
        let table = ui
            .table(&columns, files.visible.len())
            .row_height(36)
            .h_fill()
            .sort(&mut files.sort)
            .selection(&mut selected)
            .show(|row, i| {
                let item = &files.entries[files.visible[i]];
                row.cell(|ui| {
                    let mut checked = files.selected.contains(&i);
                    if ui
                        .checkbox(&mut checked, "")
                        .aria_label(format!("选择 {}", item.name))
                        .changed()
                    {
                        check = Some((i, checked));
                    }
                });
                row.cell(|ui| {
                    let icon = match item.kind.as_str() {
                        "directory" => IconName::Folder,
                        "link" => IconName::Link,
                        _ => IconName::File,
                    };
                    if ui
                        .button(&item.name)
                        .icon(icon)
                        .link()
                        .tooltip(&item.name)
                        .clicked()
                    {
                        action = Some(("open", i));
                    }
                });
                row.text(size_text(item));
                let date = chrono::DateTime::from_timestamp(item.modified, 0)
                    .map(|v| {
                        v.with_timezone(&chrono::Local)
                            .format("%Y/%m/%d %H:%M:%S")
                            .to_string()
                    })
                    .unwrap_or_else(|| "—".into());
                row.text(date);
                row.cell(|ui| {
                    ui.row().gap(6).children(|ui| {
                        if ui.button("下载").small().link().clicked() {
                            action = Some(("download", i));
                        }
                        let trigger = ui
                            .button("更多")
                            .small()
                            .link()
                            .icon_end(IconName::ChevronDown)
                            .response();
                        ui.dropdown_menu(&trigger).children(|ui| {
                            let favorite = favorites.is_some_and(|v| v.contains(&item.path));
                            for (op, label) in [
                                ("rename", "重命名"),
                                ("edit", "编辑文本"),
                                ("move", "移动"),
                                ("copy", "复制"),
                                ("cut", "剪切"),
                                ("favorite", if favorite { "取消收藏" } else { "收藏" }),
                                ("delete", "删除"),
                            ] {
                                if op == "edit" && item.kind != "file" {
                                    continue;
                                }
                                if ui
                                    .menu_item(label)
                                    .when(op == "delete", |item| item.danger())
                                    .clicked()
                                {
                                    action = Some((op, i));
                                }
                            }
                        });
                    });
                });
            });
        remember_scroll(ui, table.response(), &mut files.scroll);
        if let Some((i, checked)) = check {
            if checked {
                files.selected.insert(i);
            } else {
                files.selected.remove(&i);
            }
        } else {
            files.selected = selected;
        }
        let action = action
            .or_else(|| table.activated().map(|i| ("open", i)))
            .map(|(op, i)| (op, files.entries[files.visible[i]].clone()));
        if table.sort_changed() {
            files.filter();
        }
        let Some((op, item)) = action else { return };
        match op {
            "open" if item.kind == "directory" => match files.navigate(&item.path) {
                Ok(()) => self.load_files(ui),
                Err(error) => self.error = Some(error),
            },
            "open" | "edit" => {
                let epoch = files.epoch;
                let serial = files.serial.clone();
                files.busy = true;
                self.spawn(ui, move |backend| {
                    UiEvent::Files(if op == "edit" {
                        let result = backend.read_text(&serial, &item.path);
                        Event::Text(epoch, item.path, result)
                    } else {
                        Event::Preview(epoch, backend.preview_file(&serial, &item.path))
                    })
                });
            }
            "rename" | "move" => files.ask(ui, op, Some(&item)),
            "copy" | "cut" => {
                files.clipboard = Some((op == "cut", vec![item.path]));
                self.notice = Some(
                    if op == "cut" {
                        "已剪切，可进入目标目录后粘贴"
                    } else {
                        "已复制，可进入目标目录后粘贴"
                    }
                    .into(),
                );
            }
            "download" => files.pick(ui, vec![item.path], FileDialog::open_folder()),
            "delete" => files.confirm(ui, Confirm::Delete(vec![item.path])),
            "favorite" => {
                let favorite = favorites.is_some_and(|v| v.contains(&item.path));
                self.remember_path(ui, item.path, Some(!favorite));
            }
            _ => {}
        }
    }

    fn file_picker(&mut self, ui: &mut Ui<'_>) {
        let files = &mut self.files;
        let (mut request, paths) = if let Some(result) = ui.file_dialog_outcome("file-transfer") {
            let Some(request) = files.picker.take() else {
                return;
            };
            match result {
                FileDialogOutcome::Chosen(paths) => (request, paths),
                FileDialogOutcome::Unavailable => {
                    self.error = Some("无法打开系统文件选择器".into());
                    return;
                }
                _ => return,
            }
        } else if !ui.dropped_files().is_empty()
            && files.prompt.is_none()
            && files.confirm.is_none()
            && files.editor.is_none()
            && !files.loading
            && !files.busy
            && files.error.is_none()
        {
            (
                TransferRequest {
                    serial: files.serial.clone(),
                    direction: "upload".into(),
                    sources: vec![],
                    destination: files.path().into(),
                    overwrite: files.overwrite,
                },
                ui.dropped_files(),
            )
        } else {
            return;
        };
        let Some(paths) = paths
            .iter()
            .map(|p| p.to_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
        else {
            self.error = Some("本地路径包含非 UTF-8 字符，请重命名后重试。".into());
            return;
        };
        if request.direction == "upload" {
            request.sources = paths;
        } else if let Some(folder) = paths.into_iter().next() {
            request.destination = folder;
        } else {
            return;
        }
        if request.overwrite {
            files.confirm(ui, Confirm::Overwrite(request));
        } else {
            self.transfer(ui, request);
        }
    }

    fn file_prompt(&mut self, ui: &mut Ui<'_>) {
        let files = &mut self.files;
        let parent = files.path().to_owned();
        let Some(prompt) = files.prompt.as_mut() else {
            return;
        };
        let title = match prompt.action {
            "mkdir" => "新建目录",
            "create" => "新建文件",
            "rename" => "重命名",
            _ => "移动文件",
        };
        let target = ui
            .dialog("file-name")
            .title(title)
            .children(|ui| {
                let moving = prompt.action == "move";
                ui.text(if moving {
                    "输入目标目录（绝对路径）"
                } else {
                    "文件名不能包含 /，也不能是 . 或 .."
                })
                .muted();
                let enter = ui
                    .text_input(&mut prompt.value)
                    .w_fill()
                    .aria_label(title)
                    .autofocus()
                    .submitted();
                let path = if moving {
                    prompt
                        .value
                        .starts_with('/')
                        .then(|| prompt.value.clone())
                        .ok_or_else(|| "请输入设备绝对路径".to_owned())
                } else {
                    child_path(&parent, &prompt.value)
                };
                if let Err(message) = &path {
                    if !prompt.value.is_empty() {
                        ui.alert(message).danger();
                    }
                }
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button("取消").clicked() {
                        ui.close_dialog("file-name");
                        return None;
                    }
                    if ui
                        .button("确认")
                        .primary()
                        .disabled(path.is_err())
                        .clicked()
                        || enter
                    {
                        return path.ok();
                    }
                    None
                })
            })
            .flatten();
        if let Some(path) = target {
            ui.close_dialog("file-name");
            let (paths, target) = if prompt.source.is_empty() {
                (vec![path], None)
            } else {
                (vec![prompt.source.clone()], Some(path))
            };
            let action = prompt.action;
            files.prompt = None;
            self.file_action(ui, action, paths, target, false);
        } else if !ui.is_dialog_open("file-name") {
            files.prompt = None;
        }
    }

    fn file_editor(&mut self, ui: &mut Ui<'_>) {
        let files = &mut self.files;
        let Some(editor) = files.editor.as_mut() else {
            return;
        };
        let save = ui
            .dialog("file-editor")
            .title(format!("编辑 {}", editor.path))
            .children(|ui| {
                ui.textarea(&mut editor.content)
                    .mono()
                    .multiline(20)
                    .w_fill()
                    .aria_label("文件内容")
                    .disabled(files.busy);
                if let Some(error) = &editor.error {
                    ui.alert(error).danger();
                }
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button("取消").disabled(files.busy).clicked() {
                        ui.close_dialog("file-editor");
                    }
                    ui.button("保存到设备")
                        .primary()
                        .loading(files.busy)
                        .clicked()
                })
            });
        if save == Some(true) {
            files.confirm(ui, Confirm::Save);
        } else if ui.dialog_dismissed("file-editor")
            && (files.busy || editor.content != editor.original)
        {
            ui.open_dialog("file-editor");
        } else if !ui.is_dialog_open("file-editor") {
            files.editor = None;
        }
    }

    fn file_confirm(&mut self, ui: &mut Ui<'_>) {
        let files = &mut self.files;
        let Some(action) = &files.confirm else { return };
        let (title, detail, label) = match action {
            Confirm::Delete(paths) => (
                format!("永久删除 {} 项？", paths.len()),
                format!(
                    "此操作无法撤销。\n{}",
                    paths
                        .iter()
                        .take(5)
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                "删除",
            ),
            Confirm::Overwrite(request) => (
                "允许覆盖同名文件？".into(),
                format!(
                    "{}将覆盖目标目录中的同名文件。\n{}",
                    if request.direction == "upload" {
                        "上传"
                    } else {
                        "下载"
                    },
                    request.destination
                ),
                "继续",
            ),
            Confirm::Save => (
                "保存并替换设备上的此文本文件？".into(),
                files
                    .editor
                    .as_ref()
                    .map(|e| e.path.clone())
                    .unwrap_or_default(),
                "保存",
            ),
        };
        let confirmed = ui
            .alert_dialog("file-confirm", title)
            .description(detail)
            .cancel("取消")
            .confirm(label)
            .danger()
            .confirmed();
        if confirmed {
            match files.confirm.take() {
                Some(Confirm::Delete(paths)) => self.file_action(ui, "delete", paths, None, false),
                Some(Confirm::Overwrite(req)) => self.transfer(ui, req),
                Some(Confirm::Save) => {
                    let Some(editor) = &mut files.editor else {
                        return;
                    };
                    editor.error = None;
                    let (path, original, content) = (
                        editor.path.clone(),
                        editor.original.clone(),
                        editor.content.clone(),
                    );
                    let epoch = files.epoch;
                    let serial = files.serial.clone();
                    files.busy = true;
                    self.spawn(ui, move |backend| {
                        UiEvent::Files(Event::Saved(
                            epoch,
                            backend.write_text(&serial, &path, &content, &original),
                        ))
                    });
                }
                None => {}
            }
        } else if !ui.is_dialog_open("file-confirm") {
            files.confirm = None;
        }
    }

    pub(super) fn draw_files(&mut self, ui: &mut Ui<'_>) {
        let serial = self.selected_serial().unwrap_or_default();
        if self.files.serial != serial {
            self.load_files(ui);
        }
        let offline = serial.is_empty();
        let compact = ui.window_size().1 < 620.;
        ui.card()
            .fill()
            .p(if compact { 8 } else { 14 })
            .gap(if compact { 4 } else { 8 })
            .children(|ui| {
                ui.column()
                    .w_fill()
                    .disabled(offline || self.files.busy)
                    .children(|ui| self.file_address(ui));
                let unavailable =
                    offline || self.files.loading || self.files.busy || self.files.error.is_some();
                ui.column()
                    .w_fill()
                    .disabled(unavailable)
                    .children(|ui| self.file_toolbar(ui));
                if let Some(error) = &self.files.error {
                    ui.alert(error).danger();
                } else if self.files.loading && self.files.listed_path.is_none() {
                    ui.column().fill().center().gap(8).children(|ui| {
                        ui.spinner();
                        ui.text("正在读取目录…").muted();
                    });
                } else if self.files.visible.is_empty() {
                    ui.empty(if offline {
                        "请选择已连接设备"
                    } else if self.files.entries.is_empty() {
                        "目录为空"
                    } else {
                        "没有匹配的文件"
                    });
                } else {
                    ui.column()
                        .fill()
                        .disabled(unavailable)
                        .children(|ui| self.file_table(ui));
                }
                ui.text(if ui.files_hovering() && !unavailable {
                    "松开以上传到当前目录"
                } else {
                    "支持拖入本地文件或目录上传。设备复制／移动遇到同名项会停止，已完成的项会保留。"
                })
                .muted();
            });
        if !offline {
            self.file_picker(ui);
            self.file_prompt(ui);
            self.file_editor(ui);
            self.file_confirm(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_loading_is_centered_and_refresh_keeps_entries() {
        let root = tempfile::tempdir().unwrap();
        let mut app = ui_tests::fixture(root.path());
        app.page = Page::Files;
        app.files.loading = true;
        let mut ctx = cpui::Context::new(options("Rscrcpy").themes.0);
        let mut target = cpui::Offscreen::new(1140., 780., 1.).unwrap();
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        assert!(ui_tests::visible(&ctx, "notes.txt"));
        app.files.listed_path = None;
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        let b = ctx
            .accessibility()
            .nodes
            .iter()
            .find_map(|(_, n)| {
                (n.value() == Some("正在读取目录…"))
                    .then(|| n.bounds())
                    .flatten()
            })
            .unwrap();
        assert!(((b.x0 + b.x1) / 2. - 570.).abs() < 4.);
        assert!(b.y0 > 450. && b.y1 < 600.);
        ui_tests::write_snapshot(&target, "loading");
    }

    #[test]
    fn file_navigation_replaces_forward_history_and_keeps_names_local() {
        let mut files = FileBrowser::default();
        files.navigate("/sdcard/").unwrap();
        files.navigate("/sdcard/Download").unwrap();
        files.position = 0;
        files.navigate("/").unwrap();
        assert_eq!(files.history, ["/sdcard", "/"]);
        assert_eq!(files.path(), "/");
        assert!(files.navigate("relative").is_err());
        assert_eq!(child_path("/", "测试 1.txt").unwrap(), "/测试 1.txt");
        for name in ["", ".", "..", "one/two", "a\0b"] {
            assert!(child_path("/sdcard", name).is_err());
        }
    }

    #[test]
    fn file_selection_tracks_the_same_items_across_sort_and_search() {
        let mut files = FileBrowser::default();
        for (name, size) in [("B.txt", 3), ("A.txt", 8), ("c.pdf", 0)] {
            files.entries.push(FileEntry {
                name: name.into(),
                path: format!("/{name}"),
                size,
                modified: 0,
                kind: "file".into(),
            });
        }
        files.filter();
        files.selected.insert(0);
        files.sort = Some(Sort::ascending(1));
        files.filter();
        assert_eq!(files.selected_paths(), ["/B.txt"]);
        files.sort = Some(Sort::descending(2));
        files.search = "TXT".into();
        files.filter();
        assert_eq!(files.visible, [1, 0]);
        assert_eq!(files.selected_paths(), ["/B.txt"]);
        files.search = "pdf".into();
        files.filter();
        assert!(files.selected.is_empty());
    }
}
