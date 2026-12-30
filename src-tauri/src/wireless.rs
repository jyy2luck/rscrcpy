use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Usb,
    Connect,
    Pair,
    Qr,
}

pub(super) struct Wireless {
    mode: Mode,
    host: String,
    port: u16,
    pairing_port: u16,
    code: String,
    busy: bool,
    scanning: bool,
    image: Option<Bitmap>,
    cancel: Option<Arc<AtomicBool>>,
    status: String,
    error: Option<String>,
}

impl Default for Wireless {
    fn default() -> Self {
        Self {
            mode: Mode::Connect,
            host: String::new(),
            port: 5555,
            pairing_port: 37000,
            code: String::new(),
            busy: false,
            scanning: false,
            image: None,
            cancel: None,
            status: String::new(),
            error: None,
        }
    }
}

pub(super) enum Event {
    Manual(bool, Result<String>),
    Scan(Result<String>),
    Qr(Arc<AtomicBool>, Result<Step>),
}

pub(super) enum Step {
    Retrying(String),
    Pairing,
    Paired(String),
    Connected,
}

fn split_endpoint(serial: &str) -> Option<(String, u16)> {
    let (host, port) = serial.rsplit_once(':')?;
    let host = if host.contains(':') {
        host.strip_prefix('[')?.strip_suffix(']')?
    } else {
        host
    };
    let port = port.parse().ok()?;
    (!host.is_empty() && port != 0).then(|| (host.to_owned(), port))
}

fn connect_many(backend: &Backend, history: Option<&[String]>, limit: usize) -> Result<String> {
    let mut targets = Vec::new();
    let mut names = Vec::new();
    let mut errors = Vec::new();
    if let Some(devices) = history {
        for serial in devices {
            if let Some(endpoint) = split_endpoint(serial) {
                targets.push(endpoint);
            } else {
                names.push(serial.as_str());
            }
        }
    }
    if history.is_none() || !names.is_empty() {
        match backend.discover_services() {
            Ok(services) => {
                for s in services.into_iter().filter(|s| s.kind == "connect") {
                    if history.is_none()
                        || names
                            .iter()
                            .any(|serial| serial.split('.').next() == Some(&s.name))
                    {
                        targets.push((s.host, s.port));
                    }
                }
            }
            Err(e) => errors.push(e),
        }
    }
    targets.sort();
    targets.dedup();
    let mut success = 0;
    for group in targets.chunks(limit.clamp(1, 16)) {
        thread::scope(|scope| {
            let jobs: Vec<_> = group
                .iter()
                .map(|(host, port)| scope.spawn(move || backend.connect(host, *port)))
                .collect();
            for job in jobs {
                match job.join() {
                    Ok(Ok(_)) => success += 1,
                    Ok(Err(e)) => errors.push(e),
                    Err(_) => errors.push("无线连接任务异常退出".into()),
                }
            }
        });
    }
    if !errors.is_empty() {
        return Err(format!("已连接 {success} 台设备\n{}", errors.join("\n")));
    }
    if success > 0 {
        return Ok(format!("已连接 {success} 台无线设备"));
    }
    if history.is_some() {
        return Ok(String::new());
    }
    Err("未发现可连接设备，请打开手机的无线调试，并确保处于同一网络。".into())
}

fn qr_image(name: &str, password: &str) -> Result<Bitmap> {
    let code = qrcode::QrCode::new(format!("WIFI:T:ADB;S:{name};P:{password};;"))
        .map_err(|e| e.to_string())?;
    let mask = code
        .render::<char>()
        .dark_color('#')
        .min_dimensions(220, 220)
        .build();
    let side = mask.lines().count() as u32;
    let pixels: Vec<_> = mask
        .lines()
        .flat_map(str::bytes)
        .flat_map(|p| if p == b'#' { [0, 0, 0, 255] } else { [255; 4] })
        .collect();
    Bitmap::from_rgba(side, side, pixels).ok_or_else(|| "无法生成配对二维码".to_owned())
}

fn pair_qr(
    backend: &Backend,
    name: &str,
    password: &str,
    cancel: &AtomicBool,
    deadline: Instant,
    report: impl Fn(Step),
) -> Result<Step> {
    let check = || {
        if cancel.load(Ordering::Acquire) {
            Err("配对已取消".to_owned())
        } else if Instant::now() >= deadline {
            Err("二维码已超时，请刷新后重试。".to_owned())
        } else {
            Ok(())
        }
    };
    let host = loop {
        check()?;
        let services = match backend.discover_services() {
            Ok(services) => services,
            Err(error) => {
                check()?;
                report(Step::Retrying(error));
                thread::sleep(Duration::from_millis(1500));
                continue;
            }
        };
        check()?;
        if let Some(s) = services
            .iter()
            .find(|s| s.kind == "pair" && s.name.split('.').next() == Some(name))
        {
            report(Step::Pairing);
            check()?;
            backend.pair_service(&s.host, s.port, password)?;
            break s.host.clone();
        }
        thread::sleep(Duration::from_millis(1500));
    };
    check()?;
    report(Step::Paired(host.clone()));
    for _ in 0..8 {
        check()?;
        let services = backend.discover_services()?;
        check()?;
        if let Some(s) = services
            .iter()
            .find(|s| s.kind == "connect" && s.host == host)
        {
            backend.connect(&host, s.port)?;
            return Ok(Step::Connected);
        }
        thread::sleep(Duration::from_secs(1));
    }
    Err("配对成功，可切换到手动连接填写连接端口。".into())
}

impl NativeApp {
    pub(super) fn reconnect(&mut self, ui: &Ui<'_>, serial: String) {
        if let Some((host, port)) = split_endpoint(&serial) {
            self.spawn(ui, move |b| UiEvent::Operation(b.connect(&host, port)));
        } else {
            self.discover_connect(ui);
        }
    }

    pub(super) fn auto_reconnect(&mut self, ui: &Ui<'_>) {
        let devices: Vec<_> = self
            .devices
            .iter()
            .filter(|d| d.connection == "wireless" && d.status == "offline")
            .map(|d| d.serial.clone())
            .collect();
        if devices.is_empty() {
            return;
        }
        let limit = self.runtime.settings.concurrency as usize;
        self.spawn(ui, move |b| {
            UiEvent::Operation(connect_many(&b, Some(&devices), limit))
        });
    }

    pub(super) fn discover_connect(&mut self, ui: &Ui<'_>) {
        if self.wireless.scanning {
            return;
        }
        self.wireless.scanning = true;
        let limit = self.runtime.settings.concurrency as usize;
        self.spawn(ui, move |b| {
            UiEvent::Wireless(Event::Scan(connect_many(&b, None, limit)))
        });
    }

    pub(super) fn cancel_qr(&mut self) {
        if let Some(cancel) = self.wireless.cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.wireless.image = None;
        self.wireless.status.clear();
    }

    fn begin_qr(&mut self, ui: &Ui<'_>) -> Result<()> {
        self.cancel_qr();
        let name = format!(
            "ADBQR-rscrcpy-{:016x}",
            getrandom::u64().map_err(|e| e.to_string())?
        );
        let password = (100000 + getrandom::u32().map_err(|e| e.to_string())? % 900000).to_string();
        let cancel = Arc::new(AtomicBool::new(false));
        let deadline = Instant::now() + Duration::from_secs(120);
        self.wireless.image = Some(qr_image(&name, &password)?);
        self.wireless.cancel = Some(cancel.clone());
        self.wireless.status = "请用手机无线调试中的「二维码配对设备」扫描".into();
        let sender = self.sender.clone();
        let waker = ui.waker();
        self.spawn(ui, move |b| {
            let result = pair_qr(&b, &name, &password, &cancel, deadline, |step| {
                let _ = sender.send(UiEvent::Wireless(Event::Qr(cancel.clone(), Ok(step))));
                waker.wake();
            });
            UiEvent::Wireless(Event::Qr(cancel, result))
        });
        Ok(())
    }

    pub(super) fn wireless_event(&mut self, ui: &mut Ui<'_>, event: Event) {
        let state = &mut self.wireless;
        match event {
            Event::Manual(pair, result) => {
                state.busy = false;
                match result {
                    Ok(_) if pair => {
                        state.mode = Mode::Connect;
                        state.code.clear();
                        self.notice =
                            Some("配对成功，请填写无线调试首页的连接端口继续连接。".into());
                    }
                    Ok(_) => {
                        ui.close_dialog("wireless");
                        self.notice = Some("连接成功".into());
                    }
                    Err(e) if ui.is_dialog_open("wireless") => state.error = Some(e),
                    Err(e) => self.error = Some(e),
                }
            }
            Event::Scan(result) => {
                state.scanning = false;
                match result {
                    Ok(msg) => self.notice = Some(msg),
                    Err(e) => self.error = Some(e),
                }
            }
            Event::Qr(cancel, result) => {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                match result {
                    Ok(Step::Retrying(error)) => {
                        state.status = format!("发现无线设备失败，将自动重试。{error}");
                        return;
                    }
                    Ok(Step::Pairing) => {
                        state.status = "正在配对…".into();
                        return;
                    }
                    Ok(Step::Paired(host)) => {
                        state.host = host;
                        state.status = "配对成功，正在查找连接端口…".into();
                        return;
                    }
                    Ok(Step::Connected) => {
                        ui.close_dialog("wireless");
                        self.notice = Some("无线配对并连接成功".into());
                    }
                    Err(e) => state.error = Some(e),
                }
                self.cancel_qr();
            }
        }
        self.refresh(ui);
    }

    pub(super) fn open_connect(&mut self, ui: &mut Ui<'_>) {
        self.wireless.error = None;
        ui.open_dialog("wireless");
        if self.wireless.mode == Mode::Qr {
            self.wireless.error = self.begin_qr(ui).err();
        }
    }

    fn manual_connect(&mut self, ui: &mut Ui<'_>) {
        let state = &mut self.wireless;
        let pair = state.mode == Mode::Pair;
        let port = if pair { state.pairing_port } else { state.port };
        let host = state.host.trim().to_owned();
        let code = state.code.clone();
        if host.is_empty() {
            state.error = Some("请输入手机 IP 或主机名".into());
            return;
        }
        if pair && (code.len() != 6 || !code.bytes().all(|n| n.is_ascii_digit())) {
            state.error = Some("请输入 6 位数字配对码".into());
            return;
        }
        state.host = host.clone();
        state.busy = true;
        state.error = None;
        self.spawn(ui, move |b| {
            UiEvent::Wireless(Event::Manual(
                pair,
                if pair {
                    b.pair(&host, port, &code)
                } else {
                    b.connect(&host, port)
                },
            ))
        });
    }

    pub(super) fn draw_connect(&mut self, ui: &mut Ui<'_>) {
        ui.dialog("wireless")
            .title("连接 Android 设备")
            .children(|ui| {
                let state = &mut self.wireless;
                let tabs = [
                    (Mode::Usb, "USB 连接"),
                    (Mode::Connect, "手动连接"),
                    (Mode::Pair, "配对码"),
                    (Mode::Qr, "二维码"),
                ];
                if ui
                    .tabs(&mut state.mode, &tabs)
                    .line()
                    .disabled(state.busy)
                    .aria_label("连接方式")
                    .changed()
                {
                    state.error = None;
                    state.code.clear();
                    self.cancel_qr();
                    if self.wireless.mode == Mode::Qr {
                        self.wireless.error = self.begin_qr(ui).err();
                    }
                }
                let state = &mut self.wireless;
                match state.mode {
                    Mode::Usb => {
                        ui.heading("用数据线连接手机");
                        for tip in [
                            "1. 在手机开发者选项中开启「USB 调试」。",
                            "2. 使用支持数据传输的 USB 线连接电脑。",
                            "3. 解锁手机，点击「允许 USB 调试」。",
                        ] {
                            ui.text(tip);
                        }
                        ui.text("设备会自动显示在列表中，未授权时请检查手机提示。")
                            .muted();
                        if ui.button("重新检测").loading(self.refreshing).clicked() {
                            self.refresh(ui);
                        }
                    }
                    Mode::Qr => {
                        if let Some(image) = &state.image {
                            ui.row().w_fill().justify_center().children(|ui| {
                                ui.image(image).alt("Android 无线调试配对二维码");
                            });
                            ui.text(&state.status);
                        }
                        if ui.button("刷新二维码").clicked() {
                            self.wireless.error = self.begin_qr(ui).err();
                        }
                    }
                    Mode::Connect | Mode::Pair => {
                        let pair = state.mode == Mode::Pair;
                        ui.text("手机 IP／主机名");
                        let mut submit = ui
                            .text_input(&mut state.host)
                            .w_fill()
                            .disabled(state.busy)
                            .aria_label("手机 IP 或主机名")
                            .placeholder("192.168.1.10")
                            .submitted();
                        let (label, port) = if pair {
                            ("配对端口（配对弹窗）", &mut state.pairing_port)
                        } else {
                            ("连接端口（无线调试首页）", &mut state.port)
                        };
                        ui.text(label);
                        ui.number_input(port, 1..=65535)
                            .disabled(state.busy)
                            .aria_label(label)
                            .w_fill();
                        if pair {
                            ui.text("6 位配对码");
                            submit |= ui
                                .text_input(&mut state.code)
                                .max_length(6)
                                .w_fill()
                                .disabled(state.busy)
                                .aria_label("6 位配对码")
                                .submitted();
                        }
                        ui.text("手机和电脑应位于同一网络。配对端口与连接端口通常不同。")
                            .muted();
                        if ui
                            .button(if pair { "配对" } else { "连接" })
                            .primary()
                            .loading(state.busy)
                            .clicked()
                            || submit
                        {
                            self.manual_connect(ui);
                        }
                    }
                }
                if let Some(e) = &self.wireless.error {
                    ui.alert(e).danger();
                }
            });
        if ui.dialog_dismissed("wireless") {
            self.wireless.code.clear();
            self.cancel_qr();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wireless_history_separates_endpoints_from_services() {
        assert_eq!(
            split_endpoint("192.168.1.10:5555"),
            Some(("192.168.1.10".into(), 5555))
        );
        assert_eq!(split_endpoint("[::1]:2345"), Some(("::1".into(), 2345)));
        for invalid in [
            "adb-test._adb-tls-connect._tcp",
            "::1:5555",
            "host:0",
            "phone:65536",
            ":5555",
        ] {
            assert!(split_endpoint(invalid).is_none());
        }
    }

    #[test]
    fn qr_has_a_quiet_zone_and_cancelled_or_expired_requests_never_use_adb() {
        let image = qr_image("ADBQR-rscrcpy-0123456789abcdef", "123456").unwrap();
        let (w, h) = image.size();
        assert!(w >= 220 && w == h);
        assert!(image.rgba()[..w as usize * 4].iter().all(|p| *p == 255));
        let dir = tempfile::tempdir().unwrap();
        let b = Backend::new(dir.path().into(), dir.path().into(), dir.path().into()).unwrap();
        for (cancelled, ttl, msg) in [(true, 60, "取消"), (false, 0, "超时")] {
            let err = pair_qr(
                &b,
                "unused",
                "unused",
                &AtomicBool::new(cancelled),
                Instant::now() + Duration::from_secs(ttl),
                |_| unreachable!(),
            )
            .err()
            .unwrap();
            assert!(err.contains(msg));
        }
    }

    #[cfg(unix)]
    #[test]
    fn qr_pairs_only_the_requested_service_and_connects_the_same_host() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("adb");
        std::fs::write(
            &tool,
            r#"#!/bin/sh
case "$*" in
  'mdns services')
    echo 'other-ADBQR-test _adb-tls-pairing._tcp 192.0.2.1:5010'
    echo 'ADBQR-test _adb-tls-pairing._tcp 192.0.2.2:5020'
    echo 'other _adb-tls-connect._tcp 192.0.2.1:5011'
    echo 'phone _adb-tls-connect._tcp 192.0.2.2:5021'
    ;;
  'pair 192.0.2.2:5020 123456') echo 'Successfully paired' ;;
  'connect 192.0.2.2:5021') echo 'connected' ;;
  *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let backend =
            Backend::new(dir.path().into(), dir.path().into(), dir.path().into()).unwrap();
        let result = pair_qr(
            &backend,
            "ADBQR-test",
            "123456",
            &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3),
            |_| {},
        );
        assert!(matches!(result, Ok(Step::Connected)));
    }
}
