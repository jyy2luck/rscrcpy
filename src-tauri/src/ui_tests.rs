use super::*;
use cpui::{Context, Offscreen};

pub(super) fn fixture(root: &Path) -> NativeApp {
    let backend = Backend::new(root.to_owned(), root.to_owned(), root.join("pictures")).unwrap();
    let mut app = NativeApp::new(Arc::new(backend)).unwrap();
    app.initial = false;
    app.last_refresh = Instant::now();
    app.devices = [
        ("QA-PIXEL-8", "Pixel 8 Pro", "测试工作机", "usb", "device"),
        ("192.168.1.18:39811", "Xiaomi 14", "", "wireless", "device"),
        ("QA-GALAXY", "Galaxy S23", "", "usb", "unauthorized"),
        ("192.168.1.24:5555", "OnePlus 11", "", "wireless", "offline"),
    ]
    .into_iter()
    .map(|(serial, model, remark, connection, status)| Device {
        serial: serial.into(),
        model: model.into(),
        remark: remark.into(),
        connection: connection.into(),
        status: status.into(),
        ..Default::default()
    })
    .collect();
    app.selected = Some(app.devices[0].serial.clone());
    app.fleet.inspected = app.selected.clone().unwrap();
    app.files.fixture_files("QA-PIXEL-8");
    app.apps.loaded = true;
    app.apps.items = [
        ("设置", "com.android.settings"),
        ("相机", "com.android.camera"),
    ]
    .into_iter()
    .map(|(label, package)| backend::AndroidApp {
        label: label.into(),
        package: package.into(),
        user: 0,
        activity: String::new(),
    })
    .collect();
    app
}

#[test]
fn workspace_pages() {
    let root = tempfile::tempdir().unwrap();
    let mut app = fixture(root.path());
    let (light, dark) = options("Rscrcpy").themes;
    for (width, height, theme) in [(1140, 780, light), (780, 580, dark)] {
        let mut target = Offscreen::new(width as f32, height as f32, 1.).unwrap();
        for (page, name) in [
            (Page::Devices, "devices"),
            (Page::Apps, "apps"),
            (Page::Files, "files"),
            (Page::Terminal, "terminal"),
            (Page::Settings, "settings"),
        ] {
            let mut ctx = Context::new(theme);
            if !cfg!(windows) {
                ctx.set_title_bar_insets(cpui::TitleBarInsets::new(78., 0., 28.));
            }
            app.page = page;
            app.last_refresh = Instant::now();
            for _ in 0..3 {
                ctx.frame(&mut target, &mut app);
            }
            let label = match page {
                Page::Devices => "设备状态筛选",
                Page::Apps => "安装 APK",
                Page::Files => "新建目录",
                Page::Terminal => "新建本机终端",
                Page::Settings => "配置范围",
            };
            assert!(visible(&ctx, label), "{label}");
            assert!(!visible(&ctx, "设备总览"));
            assert_eq!(
                visible(&ctx, "当前设备"),
                matches!(page, Page::Apps | Page::Files | Page::Terminal)
            );
            for action in ["刷新", "连接设备"] {
                let bounds = ctx
                    .accessibility()
                    .nodes
                    .iter()
                    .find_map(|(_, n)| (n.label() == Some(action)).then(|| n.bounds()).flatten())
                    .unwrap();
                assert!(bounds.y1 <= 56. && bounds.x1 <= width as f64);
            }
            write_snapshot(&target, name);
        }
    }
}

pub(super) fn write_snapshot(target: &Offscreen, name: &str) {
    if let Some(dir) = env::var_os("RSCRCPY_UI_SNAPSHOTS") {
        let snapshot = target.snapshot();
        let (width, height) = (snapshot.width, snapshot.height);
        let mut data = format!("P6\n{width} {height}\n255\n").into_bytes();
        for p in &snapshot.pixels {
            data.extend_from_slice(&p.to_be_bytes()[1..]);
        }
        fs::write(
            PathBuf::from(dir).join(format!("rs-{width}-{name}.ppm")),
            data,
        )
        .unwrap();
    }
}

pub(super) fn visible(ctx: &Context, label: &str) -> bool {
    ctx.accessibility()
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some(label) || n.value() == Some(label))
}

pub(super) fn click(app: &mut NativeApp, ctx: &mut Context, target: &mut Offscreen, label: &str) {
    let tree = ctx.accessibility();
    let b = tree
        .nodes
        .iter()
        .find_map(|(_, n)| (n.label() == Some(label)).then(|| n.bounds()).flatten())
        .unwrap_or_else(|| panic!("缺少 {label}"));
    let point = Some(((b.x0 + b.x1) as f32 / 2., (b.y0 + b.y1) as f32 / 2.));
    click_point(app, ctx, target, point);
}

fn click_point(
    app: &mut NativeApp,
    ctx: &mut Context,
    target: &mut Offscreen,
    point: Option<(f32, f32)>,
) {
    ctx.input.pointer = point;
    ctx.input.pressed = true;
    ctx.input.down = true;
    ctx.frame(target, app);
    ctx.input.pointer = point;
    ctx.input.released = true;
    ctx.input.down = false;
    for _ in 0..3 {
        ctx.frame(target, app);
    }
}

#[test]
fn revisiting_tabs_keeps_loaded_lists() {
    let root = tempfile::tempdir().unwrap();
    let mut app = fixture(root.path());
    let mut ctx = Context::new(options("Rscrcpy").themes.0);
    let mut target = Offscreen::new(1140., 780., 1.).unwrap();
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    assert!(visible(&ctx, "Android 工作空间"));
    if cfg!(windows) {
        assert!(visible(&ctx, "最大化"));
    }
    write_snapshot(&target, "navigation");
    for _ in 0..2 {
        click(&mut app, &mut ctx, &mut target, "应用");
        assert!(app.apps.pending.is_none());
        assert!(visible(&ctx, "相机"));
        click(&mut app, &mut ctx, &mut target, "文件");
        assert!(visible(&ctx, "notes.txt"));
        assert!(visible(&ctx, "刷新目录"));
    }
    app.apps.items.clear();
    click(&mut app, &mut ctx, &mut target, "应用");
    assert!(app.apps.pending.is_none());
    assert!(visible(&ctx, "没有匹配的应用"));
}

#[test]
fn native_interactions() {
    let root = tempfile::tempdir().unwrap();
    for (trigger, expected, name) in [
        ("连接设备", "配对码", "connect"),
        ("任务  0", "任务中心", "tasks"),
        ("修改设备备注", "输入设备备注", "remark"),
        ("待授权", "授权指引", "filtered"),
        ("选择 测试工作机 · QA-PIXEL-8", "取消选择", "batch"),
        ("设置", "配置范围", "prefs"),
        ("JSON", "应用独立配置 JSON", "json"),
    ] {
        let mut app = fixture(root.path());
        if name == "json" {
            app.page = Page::Apps;
        }
        let mut target = Offscreen::new(1140., 780., 1.).unwrap();
        let mut ctx = Context::new(
            options("Rscrcpy")
                .themes
                .0
                .with_motion_effect(cpui::MotionEffect::Popup, false),
        );
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        click(&mut app, &mut ctx, &mut target, trigger);
        write_snapshot(&target, name);
        if !visible(&ctx, expected) {
            let tree = ctx.accessibility();
            panic!(
                "{expected} missing on {trigger}. {:?}",
                tree.nodes
                    .iter()
                    .filter_map(|(_, n)| n.label())
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn return_to_devices_and_switch_online_device() {
    let root = tempfile::tempdir().unwrap();
    let mut app = fixture(root.path());
    let mut target = Offscreen::new(1140., 780., 1.).unwrap();
    let mut ctx = Context::new(
        options("Rscrcpy")
            .themes
            .0
            .with_motion_effect(cpui::MotionEffect::Popup, false),
    );
    app.page = Page::Terminal;
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    click(&mut app, &mut ctx, &mut target, "Rscrcpy");
    assert!(app.page == Page::Devices);
    let bounds = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.label() == Some("投屏"))
        .filter_map(|(_, n)| n.bounds())
        .collect::<Vec<_>>();
    assert!(bounds.len() >= 2);
    let pos = Some((293., (bounds[1].y0 + bounds[1].y1) as f32 / 2.));
    click_point(&mut app, &mut ctx, &mut target, pos);
    assert_eq!(app.selected.as_deref(), Some("192.168.1.18:39811"));
    click(&mut app, &mut ctx, &mut target, "授权指引");
    assert_eq!(app.fleet.inspected, "QA-GALAXY");
    assert_eq!(app.selected.as_deref(), Some("192.168.1.18:39811"));
}

#[test]
fn changing_devices_clears_previous_apps() {
    let root = tempfile::tempdir().unwrap();
    let mut app = fixture(root.path());
    let mut target = Offscreen::new(1140., 780., 1.).unwrap();
    let mut ctx = Context::new(options("Rscrcpy").themes.0);
    let mut list = app.devices.clone();
    list[0].status = "offline".into();
    app.sender
        .send(UiEvent::Refresh(Ok(list), Ok(vec![]), Ok(vec![])))
        .unwrap();
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.selected.as_deref(), Some("192.168.1.18:39811"));
    assert!(app.apps.items.is_empty());
    app.sender
        .send(UiEvent::Refresh(Ok(vec![]), Ok(vec![]), Ok(vec![])))
        .unwrap();
    ctx.frame(&mut target, &mut app);
    assert!(app.selected.is_none());
    assert!(visible(&ctx, "连接设备"));
    write_snapshot(&target, "empty");
}

#[test]
fn initial_window_fits_offline_inspector_and_scrolls_device_list_as_one() {
    let root = tempfile::tempdir().unwrap();
    let mut app = fixture(root.path());
    app.devices.truncate(2);
    app.devices[0].status = "offline".into();
    let (width, height) = INITIAL_SIZE;
    let mut target = Offscreen::new(width as f32, height as f32, 1.).unwrap();
    let mut ctx = Context::new(options("Rscrcpy").themes.0);
    ctx.set_title_bar_insets(cpui::TitleBarInsets::new(78., 0., 28.));
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    write_snapshot(&target, "offline");
    let bounds = |ctx: &Context, label: &str| {
        ctx.accessibility()
            .nodes
            .into_iter()
            .find_map(|(_, n)| (n.label() == Some(label)).then(|| n.bounds()).flatten())
            .unwrap_or_else(|| panic!("缺少 {label}"))
    };
    assert!(bounds(&ctx, "Rscrcpy").x0 >= 78.);
    let bottom = bounds(&ctx, "删除历史／迁移配置");
    assert!(bottom.y1 < bounds(&ctx, "打开保存目录").y0);

    for i in 2..10 {
        let mut device = app.devices[0].clone();
        device.serial = format!("QA-{i}");
        app.devices.push(device);
    }
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    let top = bounds(&ctx, "设备状态筛选").y0;
    ctx.input.pointer = Some((350., 430.));
    ctx.input.scroll = 40.;
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    write_snapshot(&target, "scroll");
    assert!(bounds(&ctx, "设备状态筛选").y0 < top);
    assert_eq!(bounds(&ctx, "删除历史／迁移配置"), bottom);
}

#[test]
fn about_expands_offline_licenses() {
    let root = tempfile::tempdir().unwrap();
    let mut app = fixture(root.path());
    app.page = Page::Settings;
    let (light, dark) = options("Rscrcpy").themes;
    for (w, h, mut theme) in [(1140, 820, light), (780, 580, dark)] {
        theme.motion = 0.;
        let mut ctx = Context::new(theme);
        let mut target = Offscreen::new(w as f32, h as f32, 1.).unwrap();
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        click(&mut app, &mut ctx, &mut target, "关于");
        assert!(visible(&ctx, "开源许可与致谢"));
        assert!(!visible(&ctx, "复制全文"));
        write_snapshot(&target, "about");
        let label = "Rscrcpy · Apache-2.0";
        click(&mut app, &mut ctx, &mut target, label);
        assert!(visible(&ctx, "复制全文"));
        write_snapshot(&target, "license");
        click(&mut app, &mut ctx, &mut target, label);
        assert!(!visible(&ctx, "复制全文"));
        if w == 1140 && cfg!(windows) {
            click(
                &mut app,
                &mut ctx,
                &mut target,
                "Android Platform-Tools · 第三方声明",
            );
            assert!(visible(&ctx, "Android used by:"));
        }
        click(&mut app, &mut ctx, &mut target, "画面");
        assert!(visible(&ctx, "最大尺寸"));
    }
}
