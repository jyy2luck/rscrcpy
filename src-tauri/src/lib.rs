mod backend;

use backend::{
    AndroidApp, Backend, Bootstrap, Device, DeviceDetails, DiscoveryService, FileEntry,
    FileRequest, LaunchRequest, Profile, RecordingInfo, RecordingRequest, SessionInfo, Settings,
    TerminalEvent, TransferEvent, TransferRequest,
};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{Manager, State};
use tauri_plugin_opener::OpenerExt;

macro_rules! blocking_command {
    ($name:ident ($($arg:ident : $ty:ty),*) -> $result:ty, $backend:ident, $expression:expr) => {
        #[tauri::command]
        async fn $name(backend: State<'_, Arc<Backend>>, $($arg: $ty),*) -> Result<$result, String> {
            let $backend = Arc::clone(&backend);
            tauri::async_runtime::spawn_blocking(move || $expression).await.map_err(|e| e.to_string())?
        }
    };
}

blocking_command!(device_details(serial: String) -> DeviceDetails, b, b.device_details(&serial));
blocking_command!(preview_device(serial: String) -> Vec<u8>, b, b.preview_device(&serial));
blocking_command!(set_remark(serial: String, remark: String) -> (), b, b.set_remark(&serial, remark));
blocking_command!(forget_device(serial: String, migrate_to: Option<String>) -> (), b, b.forget_device(&serial, migrate_to.as_deref()));
blocking_command!(enable_wireless(serial: String) -> String, b, b.enable_wireless(&serial));
blocking_command!(discover_services() -> Vec<DiscoveryService>, b, b.discover_services());
blocking_command!(pair_service(host: String, port: u16, password: String) -> String, b, b.pair_service(&host, port, &password));
blocking_command!(control_device(serial: String, action: String) -> (), b, b.control_device(&serial, &action));
blocking_command!(list_apps(serial: String) -> Vec<AndroidApp>, b, b.list_apps(&serial));
blocking_command!(launch_app(request: LaunchRequest) -> (), b, b.launch_app(request));
blocking_command!(list_files(serial: String, path: String) -> Vec<FileEntry>, b, b.list_files(&serial, &path));
blocking_command!(file_action(request: FileRequest) -> (), b, b.file_action(request));
blocking_command!(read_text(serial: String, path: String) -> String, b, b.read_text(&serial, &path));
blocking_command!(write_text(serial: String, path: String, content: String, expected: String) -> (), b, b.write_text(&serial, &path, &content, &expected));
blocking_command!(get_settings(serial: String, app: Option<String>) -> Settings, b, b.effective_settings(&serial, app.as_deref()));
blocking_command!(save_profile(serial: String, app: Option<String>, profile: Profile) -> Bootstrap, b, b.save_profile(&serial, app.as_deref(), profile));
blocking_command!(reset_profile(serial: Option<String>, app: Option<String>) -> Bootstrap, b, b.reset_profile(serial.as_deref(), app.as_deref()));
blocking_command!(save_control_order(order: Vec<String>) -> (), b, b.save_control_order(order));
blocking_command!(save_paths(serial: String, path: String, favorite: Option<bool>) -> (), b, b.save_paths(&serial, &path, favorite));
blocking_command!(export_config(path: String) -> (), b, b.export_config(&path));
blocking_command!(import_config(path: String) -> Bootstrap, b, b.import_config(&path));
blocking_command!(write_terminal(id: String, data: String) -> (), b, b.write_terminal(&id, &data));
blocking_command!(resize_terminal(id: String, columns: u16, rows: u16) -> (), b, b.resize_terminal(&id, columns, rows));
blocking_command!(close_terminal(id: String) -> (), b, b.close_terminal(&id));
blocking_command!(start_recording(request: RecordingRequest) -> RecordingInfo, b, b.start_recording(request));
blocking_command!(stop_recording(id: String) -> (), b, b.stop_recording(&id));

#[tauri::command]
fn list_recordings(backend: State<'_, Arc<Backend>>) -> Result<Vec<RecordingInfo>, String> {
    backend.list_recordings()
}

#[tauri::command]
fn open_recording(
    app: tauri::AppHandle,
    backend: State<'_, Arc<Backend>>,
    id: String,
    reveal: bool,
) -> Result<(), String> {
    let path = backend.recording_path(&id)?;
    if reveal {
        app.opener()
            .reveal_item_in_dir(path)
            .map_err(|e| e.to_string())
    } else {
        app.opener()
            .open_path(path.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|e| e.to_string())
    }
}

#[tauri::command]
fn copy_recording_path(
    app: tauri::AppHandle,
    backend: State<'_, Arc<Backend>>,
    id: String,
) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let path = backend.recording_path(&id)?;
    app.clipboard()
        .write_text(path.to_string_lossy())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn start_transfer(
    backend: State<'_, Arc<Backend>>,
    request: TransferRequest,
    output: Channel<TransferEvent>,
) -> Result<String, String> {
    backend.inner().start_transfer(request, output)
}

#[tauri::command]
fn cancel_transfer(backend: State<'_, Arc<Backend>>, id: String) -> Result<(), String> {
    backend.cancel_transfer(&id)
}

#[tauri::command]
async fn open_terminal(
    backend: State<'_, Arc<Backend>>,
    serial: Option<String>,
    columns: u16,
    rows: u16,
    output: Channel<TerminalEvent>,
) -> Result<String, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || {
        backend.open_terminal(serial, columns, rows, output)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn preview_file(
    app: tauri::AppHandle,
    backend: State<'_, Arc<Backend>>,
    serial: String,
    path: String,
) -> Result<(), String> {
    let backend = Arc::clone(&backend);
    let path = tauri::async_runtime::spawn_blocking(move || backend.preview_file(&serial, &path))
        .await
        .map_err(|e| e.to_string())??;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn screenshot_clipboard(
    app: tauri::AppHandle,
    backend: State<'_, Arc<Backend>>,
    serial: String,
) -> Result<String, String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let backend = Arc::clone(&backend);
    let path = tauri::async_runtime::spawn_blocking(move || backend.screenshot(&serial))
        .await
        .map_err(|e| e.to_string())??;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let image = tauri::image::Image::from_bytes(&bytes).map_err(|e| e.to_string())?;
    app.clipboard()
        .write_image(&image)
        .map_err(|e| format!("截图已保存至 {path}，复制失败：{e}"))?;
    Ok(path)
}

#[tauri::command]
fn focus_main(app: tauri::AppHandle) -> Result<(), String> {
    let window = app.get_webview_window("main").ok_or("主窗口已关闭")?;
    window.show().map_err(|e| e.to_string())?;
    window.unminimize().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_control(app: tauri::AppHandle, serial: String) -> Result<(), String> {
    backend::validate_serial(&serial)?;
    let label = format!(
        "control-{}",
        serial
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    if let Some(window) = app.get_webview_window(&label) {
        window.show().map_err(|e| e.to_string())?;
        return window.set_focus().map_err(|e| e.to_string());
    }
    let mut url = tauri::Url::parse("tauri://localhost").map_err(|e| e.to_string())?;
    url.query_pairs_mut().append_pair("control", &serial);
    tauri::WebviewWindowBuilder::new(
        &app,
        label,
        tauri::WebviewUrl::App(format!("index.html?{}", url.query().unwrap_or("")).into()),
    )
    .title(format!("Rscrcpy · 设备控制 · {serial}"))
    .inner_size(560.0, 220.0)
    .min_inner_size(360.0, 180.0)
    .always_on_top(true)
    .build()
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn bootstrap(backend: State<'_, Arc<Backend>>) -> Result<Bootstrap, String> {
    backend.bootstrap()
}

#[tauri::command]
async fn save_settings(
    backend: State<'_, Arc<Backend>>,
    settings: Settings,
) -> Result<Bootstrap, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.save_settings(settings))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_devices(backend: State<'_, Arc<Backend>>) -> Result<Vec<Device>, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.list_devices())
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn connect_device(
    backend: State<'_, Arc<Backend>>,
    host: String,
    port: u16,
) -> Result<String, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.connect(&host, port))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pair_device(
    backend: State<'_, Arc<Backend>>,
    host: String,
    port: u16,
    code: String,
) -> Result<String, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.pair(&host, port, &code))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn disconnect_device(backend: State<'_, Arc<Backend>>, serial: String) -> Result<(), String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.disconnect(&serial))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn start_mirror(backend: State<'_, Arc<Backend>>, serial: String) -> Result<(), String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.start_mirror(&serial))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn stop_mirror(backend: State<'_, Arc<Backend>>, serial: String) -> Result<(), String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.stop_mirror(&serial))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn list_sessions(backend: State<'_, Arc<Backend>>) -> Result<Vec<SessionInfo>, String> {
    backend.sessions()
}

#[tauri::command]
async fn screenshot(backend: State<'_, Arc<Backend>>, serial: String) -> Result<String, String> {
    let backend = Arc::clone(&backend);
    tauri::async_runtime::spawn_blocking(move || backend.screenshot(&serial))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_output_dir(
    app: tauri::AppHandle,
    backend: State<'_, Arc<Backend>>,
    serial: Option<String>,
) -> Result<(), String> {
    app.opener()
        .open_path(
            backend
                .output_dir(serial.as_deref())?
                .to_string_lossy()
                .into_owned(),
            None::<&str>,
        )
        .map_err(|e| e.to_string())
}

pub fn run() {
    let mut context = tauri::generate_context!();
    context.set_default_window_icon(Some(
        tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png"))
            .expect("无法读取 Rscrcpy 图标"),
    ));
    #[cfg(windows)]
    if let Err(error) = unsafe {
        windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            &windows::core::HSTRING::from(&context.config().identifier),
        )
    } {
        eprintln!("无法设置 Windows 应用标识：{error}");
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let save_dir = app
                .path()
                .picture_dir()
                .unwrap_or_else(|_| config_dir.clone())
                .join("Rscrcpy");
            app.manage(Arc::new(
                Backend::new(
                    config_dir,
                    app.path().resource_dir()?.join("tools"),
                    save_dir,
                )
                .map_err(std::io::Error::other)?,
            ));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            save_settings,
            list_devices,
            connect_device,
            pair_device,
            disconnect_device,
            start_mirror,
            stop_mirror,
            list_sessions,
            start_recording,
            stop_recording,
            list_recordings,
            open_recording,
            copy_recording_path,
            screenshot,
            open_output_dir,
            device_details,
            preview_device,
            set_remark,
            forget_device,
            enable_wireless,
            discover_services,
            pair_service,
            control_device,
            list_apps,
            launch_app,
            list_files,
            file_action,
            read_text,
            write_text,
            preview_file,
            start_transfer,
            cancel_transfer,
            get_settings,
            save_profile,
            reset_profile,
            save_control_order,
            save_paths,
            export_config,
            import_config,
            open_terminal,
            write_terminal,
            resize_terminal,
            close_terminal,
            open_control,
            focus_main,
            screenshot_clipboard
        ])
        .on_window_event(|window, event| {
            if window.label() == "main"
                && matches!(event, tauri::WindowEvent::CloseRequested { .. })
            {
                window.state::<Arc<Backend>>().shutdown();
                for (label, auxiliary) in window.app_handle().webview_windows() {
                    if label != "main" {
                        let _ = auxiliary.close();
                    }
                }
            }
        })
        .build(context)
        .expect("无法启动 Rscrcpy")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<Arc<Backend>>().shutdown();
            }
        });
}
