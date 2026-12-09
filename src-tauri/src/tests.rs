use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static FIXTURE_ID: AtomicU64 = AtomicU64::new(0);

fn recording_request(serial: &str) -> RecordingRequest {
    RecordingRequest {
        serial: serial.into(),
        format: "mp4".into(),
        audio: false,
        video_playback: false,
        audio_playback: false,
        orientation: 0,
        time_limit: 0,
    }
}

fn wait_recording(backend: &Backend, id: &str, status: &str) -> RecordingInfo {
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let info = backend
            .list_recordings()
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        if info.status == status {
            return info;
        }
        assert!(info.status != "error" || status == "error", "{info:?}");
        assert!(Instant::now() < deadline, "Expected {status}: {info:?}");
        thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn recording_validates_options_and_keeps_paths_literal() {
    let fixture = Fixture::new();
    let mut settings = fixture.backend.settings().unwrap();
    settings.extra_args = vec![
        "--video-source=camera".into(),
        "--no-video".into(),
        "--time-limit=1".into(),
        "--no-playback".into(),
    ];
    settings
        .scrcpy_options
        .insert("--record-format".into(), "mkv".into());
    let mut request = recording_request("phone:5555");
    request.time_limit = 12;
    request.video_playback = true;
    request.audio = true;
    let path = fixture.root.join("视频 ' $(never-executed).mp4");
    let args = recording::recording_args(&request, &settings, &path).unwrap();
    assert!(args.contains(&format!("--record={}", path.display())));
    assert!(args.contains(&"--record-format=mp4".into()));
    assert!(args.contains(&"--time-limit=12".into()));
    assert!(args.contains(&"--audio-codec=aac".into()));
    for arg in [
        "--no-video",
        "--no-audio",
        "--no-video-playback",
        "--no-playback",
        "--video-source=camera",
        "--time-limit=1",
        "--record-format=mkv",
    ] {
        assert!(!args.contains(&arg.to_owned()), "{arg}");
    }
    assert!(!path.exists());
    for format in ["../bad", "avi", ""] {
        request.format = format.into();
        assert!(fixture.backend.start_recording(request.clone()).is_err());
    }
    request.format = "mp4".into();
    request.orientation = 45;
    assert!(fixture.backend.start_recording(request.clone()).is_err());
    request.orientation = 0;
    request.time_limit = 86401;
    assert!(fixture.backend.start_recording(request).is_err());
    assert!(!fixture.root.join("screenshots").exists());
    assert!(fixture.backend.recording_path("not-owned").is_err());
}

#[cfg(unix)]
fn install_recording_fixture(fixture: &Fixture) {
    fixture.tool("adb", "exit 0");
    fixture.tool("scrcpy", r#"
for arg do
  case "$arg" in --record=*) record=${arg#--record=} ;; esac
done
test -n "$record" || exit 2
trap 'printf trailer >> "$record"; printf "Recording complete to mp4 file: %s\n" "$record"; exit 0' INT
printf header > "$record"
printf 'Recording started to mp4 file: %s\n' "$record"
while :; do sleep 0.1; done
"#);
}

#[cfg(unix)]
#[test]
fn recording_stops_gracefully_and_shutdown_finalizes_other_recordings() {
    let fixture = Fixture::new();
    install_recording_fixture(&fixture);
    let first = fixture
        .backend
        .start_recording(recording_request("ABC"))
        .unwrap();
    wait_recording(&fixture.backend, &first.id, "recording");
    assert!(fixture
        .backend
        .start_recording(recording_request("ABC"))
        .is_err());
    assert!(fixture.backend.recording_path(&first.id).is_err());
    fixture.backend.stop_recording(&first.id).unwrap();
    let done = wait_recording(&fixture.backend, &first.id, "completed");
    assert_eq!(fs::read(&done.path).unwrap(), b"headertrailer");
    fixture.backend.stop_recording(&first.id).unwrap();
    let second = fixture
        .backend
        .start_recording(recording_request("ABC"))
        .unwrap();
    let third = fixture
        .backend
        .start_recording(recording_request("DEF"))
        .unwrap();
    assert_ne!(first.path, second.path);
    wait_recording(&fixture.backend, &second.id, "recording");
    wait_recording(&fixture.backend, &third.id, "recording");
    fixture.backend.shutdown();
    for recording in fixture.backend.list_recordings().unwrap() {
        assert_eq!(recording.status, "completed", "{recording:?}");
        assert_eq!(fs::read(&recording.path).unwrap(), b"headertrailer");
    }
}

#[cfg(unix)]
#[test]
fn recording_does_not_report_success_for_incomplete_or_failed_output() {
    let fixture = Fixture::new();
    fixture.tool("adb", "exit 0");
    for script in ["exit 0", "printf 'Recording failed to file\\n'; exit 1"] {
        fixture.tool("scrcpy", script);
        let recording = fixture
            .backend
            .start_recording(recording_request("ABC"))
            .unwrap();
        let result = wait_recording(&fixture.backend, &recording.id, "error");
        assert!(result.error.is_some());
        assert_eq!(result.bytes, 0);
    }
}

#[test]
#[ignore = "Requires an authorized Android device, ESCRCPY_SMOKE_SERIAL / ESCRCPY_SMOKE_TOOLS and ffmpeg / ffprobe"]
fn real_device_recording() {
    let serial = env::var("ESCRCPY_SMOKE_SERIAL").unwrap();
    let tools = PathBuf::from(env::var("ESCRCPY_SMOKE_TOOLS").unwrap());
    let fixture = Fixture::new();
    let backend = Backend::new(
        fixture.root.join("recording-config"),
        tools,
        fixture.root.join("录屏 tests"),
    )
    .unwrap();
    struct Cleanup<'a>(&'a Backend);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            self.0.shutdown();
        }
    }
    let _cleanup = Cleanup(&backend);
    for (format, mode) in [("mp4", "timed"), ("mkv", "manual"), ("mp4", "shutdown")] {
        let mut request = recording_request(&serial);
        request.format = format.into();
        request.audio = mode == "shutdown";
        if mode == "timed" {
            request.time_limit = 4;
        }
        let recording = backend.start_recording(request).unwrap();
        wait_recording(&backend, &recording.id, "recording");
        if mode != "timed" {
            thread::sleep(Duration::from_secs(3));
            if mode == "manual" {
                backend.stop_recording(&recording.id).unwrap();
            } else {
                backend.shutdown();
            }
        }
        let result = wait_recording(&backend, &recording.id, "completed");
        assert!(result.bytes > 1000, "{result:?}");
        let output = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration:stream=codec_type,codec_name",
                "-of",
                "json",
                &result.path,
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(
            metadata["streams"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["codec_type"] == "video"),
            "{metadata}"
        );
        assert!(
            metadata["format"]["duration"]
                .as_str()
                .unwrap()
                .parse::<f64>()
                .unwrap()
                > 0.5,
            "{metadata}"
        );
        println!("{mode}: {} bytes; {metadata}", result.bytes);
        let decode = Command::new("ffmpeg")
            .args(["-v", "error", "-i", &result.path, "-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            decode.status.success(),
            "{}",
            String::from_utf8_lossy(&decode.stderr)
        );
    }
}

#[test]
fn parses_devices_and_preserves_unavailable_states() {
    let devices = parse_devices("List of devices attached\nUSB123 device product:oriole model:Pixel_6 device:oriole\n192.168.1.4:5555 offline\n[::1]:5555 unauthorized\nnoaccess no permissions (user in plugdev group)\nadb-phone._adb-tls-connect._tcp device model:Pixel_9\n* daemon started successfully\n\n");
    assert_eq!(devices.len(), 5);
    assert_eq!(devices[0].model, "Pixel 6");
    assert_eq!(devices[0].connection, "usb");
    assert_eq!(devices[1].status, "offline");
    assert_eq!(devices[2].status, "unauthorized");
    assert_eq!(devices[3].status, "no-permissions");
    assert_eq!(devices[4].connection, "wireless");
}

#[test]
fn validates_network_endpoints_and_pairing_inputs() {
    assert_eq!(endpoint(" 192.168.1.4 ", 5555).unwrap(), "192.168.1.4:5555");
    assert_eq!(endpoint("::1", 1234).unwrap(), "[::1]:1234");
    assert_eq!(endpoint("[::1]", 5555).unwrap(), "[::1]:5555");
    assert_eq!(endpoint("phone.local", 34567).unwrap(), "phone.local:34567");
    for host in [
        "",
        "x;reboot",
        "$(whoami)",
        "a b",
        "-x",
        "phone:5555",
        "a..local",
    ] {
        assert!(endpoint(host, 5555).is_err(), "{host}");
    }
    assert!(endpoint("localhost", 0).is_err());
}

#[test]
fn builds_literal_arguments_without_a_host_shell() {
    let settings = Settings {
        bitrate_mbps: 8,
        max_size: 1920,
        max_fps: 60,
        stay_awake: true,
        ..Settings::default()
    };
    let serial = "device;$(echo-pwned)";
    let args = mirror_args(serial, &settings);
    assert_eq!(args[1], serial);
    assert!(args.contains(&"--max-size=1920".to_owned()));
    assert!(args.contains(&"--no-audio".to_owned()));
    assert!(args.contains(&"--stay-awake".to_owned()));
    assert!(!args.contains(&"--show-touches".to_owned()));
    assert!(validate_serial("\n").is_err());
    assert!(validate_serial("").is_err());
}

struct Fixture {
    root: PathBuf,
    backend: Backend,
}

impl Fixture {
    fn new() -> Self {
        let root = env::temp_dir().join(format!(
            "rscrcpy test {}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            FIXTURE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let tools = root.join("tools");
        fs::create_dir_all(&tools).unwrap();
        let backend = Backend::new(root.join("config"), tools, root.join("screenshots")).unwrap();
        Self { root, backend }
    }

    #[cfg(unix)]
    fn tool(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.backend.tools_dir.join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.backend.shutdown();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn saves_replaces_and_reloads_settings() {
    let fixture = Fixture::new();
    let mut settings = fixture.backend.settings().unwrap();
    settings.max_fps = 30;
    fixture.backend.save_settings(settings.clone()).unwrap();
    settings.bitrate_mbps = 12;
    fixture.backend.save_settings(settings).unwrap();
    let reloaded = Backend::new(
        fixture.root.join("config"),
        fixture.root.join("tools"),
        fixture.root.join("unused"),
    )
    .unwrap();
    assert_eq!(reloaded.settings().unwrap().max_fps, 30);
    assert_eq!(reloaded.settings().unwrap().bitrate_mbps, 12);
    assert_eq!(
        fs::read_dir(fixture.root.join("config")).unwrap().count(),
        1
    );
}

#[test]
fn rejects_invalid_settings_without_overwriting_good_data() {
    let fixture = Fixture::new();
    let mut settings = fixture.backend.settings().unwrap();
    fixture.backend.save_settings(settings.clone()).unwrap();
    let before = fs::read(&fixture.backend.config_path).unwrap();
    settings.bitrate_mbps = 0;
    assert!(fixture.backend.save_settings(settings).is_err());
    assert_eq!(fs::read(&fixture.backend.config_path).unwrap(), before);
}

#[test]
fn preserves_corrupt_configuration() {
    let fixture = Fixture::new();
    fs::write(&fixture.backend.config_path, "{bad json").unwrap();
    let result = Backend::new(
        fixture.root.join("config"),
        fixture.root.join("tools"),
        fixture.root.join("screenshots"),
    );
    assert!(result.is_err());
    assert_eq!(
        fs::read_to_string(&fixture.backend.config_path).unwrap(),
        "{bad json"
    );
}

#[test]
fn profiles_inherit_and_preserve_explicit_false_and_app_precedence() {
    let fixture = Fixture::new();
    let mut global = fixture.backend.settings().unwrap();
    global.audio = true;
    global
        .scrcpy_options
        .insert("--always-on-top".into(), true.into());
    fixture.backend.save_settings(global).unwrap();
    fixture.backend.save_profile("ABC", None, serde_json::from_value(serde_json::json!({"maxFps":30,"audio":false,"scrcpyOptions":{"--always-on-top":false}})).unwrap()).unwrap();
    fixture
        .backend
        .save_profile(
            "ABC",
            Some("org.example@10"),
            serde_json::from_value(
                serde_json::json!({"maxFps":24,"scrcpyOptions":{"--new-display":"1920x1080"}}),
            )
            .unwrap(),
        )
        .unwrap();
    let device = fixture.backend.effective_settings("ABC", None).unwrap();
    assert_eq!(device.max_fps, 30);
    assert!(!device.audio);
    assert_eq!(device.scrcpy_options["--always-on-top"], false);
    let app = fixture
        .backend
        .effective_settings("ABC", Some("org.example@10"))
        .unwrap();
    assert_eq!(app.max_fps, 24);
    assert!(!app.audio);
    assert!(fixture
        .backend
        .save_profile(
            "ABC",
            None,
            serde_json::from_value(serde_json::json!({"adbPath":"/bad"})).unwrap()
        )
        .is_err());
    fixture
        .backend
        .reset_profile(Some("ABC"), Some("org.example@10"))
        .unwrap();
    assert_eq!(
        fixture
            .backend
            .effective_settings("ABC", Some("org.example@10"))
            .unwrap()
            .max_fps,
        30
    );
    fixture.backend.reset_profile(Some("ABC"), None).unwrap();
    assert!(
        fixture
            .backend
            .effective_settings("ABC", None)
            .unwrap()
            .audio
    );
}

#[test]
fn imports_legacy_and_rejects_invalid_config_without_data_loss() {
    let fixture = Fixture::new();
    let path = fixture.root.join("legacy.json");
    fs::write(&path,serde_json::to_vec(&serde_json::json!({"common":{"saveDir":display_path(fixture.root.join("pictures")),"autoConnect":true,"scrcpyAppend":"--window-title 'Legacy device' --always-on-top"},"launch":{"ABC":{"10_org.example":{"scrcpy":{"--max-fps":20},"landscape":true}}},"scrcpy":{"global":{"--max-fps":30,"--no-audio":true,"--video-bit-rate":"12M"},"ABC":{"--max-fps":24}},"device":{"ABC":{"name":"Pixel","remark":"测试手机","serialNo":"physical"}}})).unwrap()).unwrap();
    fixture
        .backend
        .import_config(path.to_str().unwrap())
        .unwrap();
    assert_eq!(fixture.backend.settings().unwrap().max_fps, 30);
    assert_eq!(fixture.backend.settings().unwrap().bitrate_mbps, 12);
    assert_eq!(
        fixture.backend.settings().unwrap().extra_args,
        vec!["--window-title=Legacy device", "--always-on-top"]
    );
    let app = fixture
        .backend
        .effective_settings("ABC", Some("org.example@10"))
        .unwrap();
    assert_eq!(app.max_fps, 20);
    assert_eq!(app.scrcpy_options["--new-display"], "1920x1080");
    assert_eq!(
        fixture
            .backend
            .effective_settings("ABC", None)
            .unwrap()
            .max_fps,
        24
    );
    assert_eq!(
        fixture.backend.configuration().unwrap().devices["ABC"].remark,
        "测试手机"
    );
    let exported = fixture.root.join("export.json");
    fixture
        .backend
        .export_config(exported.to_str().unwrap())
        .unwrap();
    fixture
        .backend
        .import_config(exported.to_str().unwrap())
        .unwrap();
    let before = fs::read(&fixture.backend.config_path).unwrap();
    let mut invalid = serde_json::to_value(fixture.backend.configuration().unwrap()).unwrap();
    invalid["appProfiles"] = serde_json::json!({"ABC/org.example@0":{"bitrateMbps":0}});
    fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert!(fixture
        .backend
        .import_config(path.to_str().unwrap())
        .is_err());
    assert_eq!(fs::read(&fixture.backend.config_path).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn remembers_devices_and_migrates_profiles_without_repeated_writes() {
    let fixture = Fixture::new();
    fixture.tool(
        "adb",
        "printf 'List of devices attached\\nABC device model:Pixel_8\\n'",
    );
    fixture.backend.list_devices().unwrap();
    fixture
        .backend
        .save_profile(
            "ABC",
            Some("org.example@0"),
            serde_json::from_value(serde_json::json!({"maxFps":25})).unwrap(),
        )
        .unwrap();
    fixture
        .backend
        .save_paths("ABC", "/sdcard/Download", Some(true))
        .unwrap();
    fixture
        .backend
        .set_remark("ABC", "My Pixel".into())
        .unwrap();
    let modified = fs::metadata(&fixture.backend.config_path)
        .unwrap()
        .modified()
        .unwrap();
    let devices = fixture.backend.list_devices().unwrap();
    assert_eq!(devices[0].remark, "My Pixel");
    assert_eq!(
        fs::metadata(&fixture.backend.config_path)
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    assert!(fixture.backend.forget_device("ABC", None).is_err());
    fixture
        .backend
        .save_profile(
            "ABC",
            None,
            serde_json::from_value(serde_json::json!({"maxFps":30})).unwrap(),
        )
        .unwrap();
    fixture.tool(
        "adb",
        "printf 'List of devices attached\\n192.168.0.2:5555 device model:Pixel_8\\n'",
    );
    fixture.backend.list_devices().unwrap();
    fixture
        .backend
        .forget_device("ABC", Some("192.168.0.2:5555"))
        .unwrap();
    assert!(!fixture
        .backend
        .configuration()
        .unwrap()
        .devices
        .contains_key("ABC"));
    assert_eq!(
        fixture
            .backend
            .effective_settings("192.168.0.2:5555", None)
            .unwrap()
            .max_fps,
        30
    );
    assert_eq!(
        fixture
            .backend
            .effective_settings("192.168.0.2:5555", Some("org.example@0"))
            .unwrap()
            .max_fps,
        25
    );
    assert_eq!(
        fixture.backend.configuration().unwrap().favorites["192.168.0.2:5555"],
        vec!["/sdcard/Download"]
    );
}

#[cfg(unix)]
fn fake_filesystem_adb(fixture: &Fixture) {
    use std::os::unix::fs::PermissionsExt;
    let path = fixture.backend.tools_dir.join("adb");
    fs::write(
        &path,
        r##"#!/usr/bin/env python3
import os,sys,subprocess,shutil,stat,time
args=sys.argv[1:]
if args[:1]==['-s']: args=args[2:]
if args[0]=='shell':
    os.environ['PATH']=os.path.dirname(__file__)+os.pathsep+os.environ['PATH']
    sys.exit(subprocess.call(['/bin/sh','-c',args[1]],env=os.environ))
if args[0] in ['push','pull']:
    if os.path.exists(os.path.join(os.path.dirname(__file__),'slow')):
        print('[ 20%] slow',end='\r',flush=True); time.sleep(20)
    shutil.copyfile(args[1],args[2]); print('[100%] copied',flush=True)
elif args[0]=='install': print('Success' if 'bad' not in args[-1] else 'Failure [INVALID_APK]')
else: sys.exit(2)
"##,
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let path = fixture.backend.tools_dir.join("stat");
    fs::write(&path,r##"#!/usr/bin/env python3
import os,sys
s=os.lstat(sys.argv[-1]); fmt=sys.argv[2]
print(fmt.replace('%f',format(s.st_mode,'x')).replace('%s',str(s.st_size)).replace('%Y',str(int(s.st_mtime))))
"##).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn file_operations_handle_quotes_newlines_and_edit_conflicts() {
    let fixture = Fixture::new();
    fake_filesystem_adb(&fixture);
    let remote = fixture.root.join("remote");
    fs::create_dir_all(&remote).unwrap();
    let name = "a'$(touch hacked);\n测试.txt";
    let source = remote.join(name);
    fs::write(&source, "original").unwrap();
    let entries = fixture
        .backend
        .list_files("ABC", remote.to_str().unwrap())
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, name);
    assert!(fixture
        .backend
        .write_text("ABC", source.to_str().unwrap(), "new", "stale")
        .is_err());
    assert_eq!(fs::read_to_string(&source).unwrap(), "original");
    fixture
        .backend
        .write_text("ABC", source.to_str().unwrap(), "new", "original")
        .unwrap();
    assert_eq!(fs::read_to_string(&source).unwrap(), "new");
    let target = remote.join("renamed.txt");
    fixture
        .backend
        .file_action(FileRequest {
            serial: "ABC".into(),
            action: "rename".into(),
            paths: vec![display_path(source)],
            target: Some(display_path(target.clone())),
        })
        .unwrap();
    assert!(target.exists());
    assert!(!remote.join("hacked").exists());
    let collision = remote.join("existing.txt");
    fs::write(&collision, "keep").unwrap();
    assert!(fixture
        .backend
        .file_action(FileRequest {
            serial: "ABC".into(),
            action: "rename".into(),
            paths: vec![display_path(target)],
            target: Some(display_path(collision.clone()))
        })
        .is_err());
    assert_eq!(fs::read_to_string(collision).unwrap(), "keep");
}

#[cfg(unix)]
#[test]
fn recursive_transfers_cancel_and_install_failures_are_reported() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let fixture = Fixture::new();
    fake_filesystem_adb(&fixture);
    let backend = Arc::new(
        Backend::new(
            fixture.root.join("transfer-config"),
            fixture.backend.tools_dir.clone(),
            fixture.root.join("pictures"),
        )
        .unwrap(),
    );
    let source = fixture.root.join("source");
    fs::create_dir_all(source.join("empty")).unwrap();
    fs::write(source.join("hello.txt"), "hello").unwrap();
    let remote = fixture.root.join("remote");
    fs::create_dir_all(&remote).unwrap();
    let run_task = |request: TransferRequest| {
        let (tx, rx) = std::sync::mpsc::channel();
        let output = Channel::new(move |body| {
            if let InvokeResponseBody::Json(json) = body {
                let _ = tx.send(serde_json::from_str::<Value>(&json).unwrap());
            }
            Ok(())
        });
        let id = backend.start_transfer(request, output).unwrap();
        (id, rx)
    };
    let wait = |rx: std::sync::mpsc::Receiver<Value>| loop {
        let event = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        if ["completed", "error", "cancelled"].contains(&event["status"].as_str().unwrap_or("")) {
            break event;
        }
    };
    let request = TransferRequest {
        serial: "ABC".into(),
        direction: "upload".into(),
        sources: vec![display_path(source.clone())],
        destination: display_path(remote.clone()),
        overwrite: false,
    };
    let (_, rx) = run_task(request.clone());
    assert_eq!(wait(rx)["status"], "completed");
    assert_eq!(
        fs::read_to_string(remote.join("source/hello.txt")).unwrap(),
        "hello"
    );
    assert!(remote.join("source/empty").is_dir());
    fs::write(source.join("hello.txt"), "different").unwrap();
    let (_, rx) = run_task(request);
    assert_eq!(wait(rx)["status"], "error");
    assert_eq!(
        fs::read_to_string(remote.join("source/hello.txt")).unwrap(),
        "hello"
    );
    let download = fixture.root.join("download");
    let (_, rx) = run_task(TransferRequest {
        serial: "ABC".into(),
        direction: "download".into(),
        sources: vec![display_path(remote.join("source"))],
        destination: display_path(download.clone()),
        overwrite: false,
    });
    assert_eq!(wait(rx)["status"], "completed");
    assert_eq!(
        fs::read_to_string(download.join("source/hello.txt")).unwrap(),
        "hello"
    );
    fs::write(fixture.backend.tools_dir.join("slow"), "").unwrap();
    let (id, rx) = run_task(TransferRequest {
        serial: "ABC".into(),
        direction: "upload".into(),
        sources: vec![display_path(source.join("hello.txt"))],
        destination: display_path(remote.clone()),
        overwrite: false,
    });
    loop {
        let event = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        if event["status"] == "running" {
            break;
        }
    }
    thread::sleep(Duration::from_millis(150));
    backend.cancel_transfer(&id).unwrap();
    assert_eq!(wait(rx)["status"], "cancelled");
    assert!(!remote.join("hello.txt").exists());
    assert!(fs::read_dir(&remote).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains("rscrcpy-")));
    fs::remove_file(fixture.backend.tools_dir.join("slow")).unwrap();
    let apk = fixture.root.join("bad.apk");
    fs::write(&apk, "not an apk").unwrap();
    let (_, rx) = run_task(TransferRequest {
        serial: "ABC".into(),
        direction: "install".into(),
        sources: vec![display_path(apk)],
        destination: String::new(),
        overwrite: false,
    });
    let event = wait(rx);
    assert_eq!(event["status"], "error");
    assert!(event["error"].as_str().unwrap().contains("Failure"));
    backend.shutdown();
}

#[cfg(unix)]
#[test]
fn local_pty_accepts_input_resizes_and_reaps_sessions() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let fixture = Fixture::new();
    let backend = Arc::new(
        Backend::new(
            fixture.root.join("pty-config"),
            fixture.backend.tools_dir.clone(),
            fixture.root.join("pictures"),
        )
        .unwrap(),
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let output = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            let _ = tx.send(serde_json::from_str::<Value>(&json).unwrap());
        }
        Ok(())
    });
    let id = backend.open_terminal(None, 80, 24, output).unwrap();
    backend.resize_terminal(&id, 100, 30).unwrap();
    backend
        .write_terminal(&id, "printf 'PTY_%s\\n' 'WORKS'; exit\n")
        .unwrap();
    let mut bytes = Vec::new();
    loop {
        let event = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        if event["type"] == "exit" {
            break;
        }
        if let Some(data) = event["bytes"].as_array() {
            bytes.extend(data.iter().map(|v| v.as_u64().unwrap() as u8));
        }
    }
    assert!(String::from_utf8_lossy(&bytes).contains("PTY_WORKS"));
    let deadline = Instant::now() + Duration::from_secs(8);
    while !backend.terminals.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn lists_devices_through_an_executable_with_spaces_in_its_path() {
    let fixture = Fixture::new();
    let mut settings = fixture.backend.settings().unwrap();
    settings
        .environment
        .insert("ESCRCPY_TEST_TOOL_ENV".into(), "literal value".into());
    fixture.backend.save_settings(settings).unwrap();
    fixture.tool("adb", "test \"$ESCRCPY_TEST_TOOL_ENV\" = 'literal value' || exit 3\ntest \"$1\" = devices || exit 2\nprintf 'List of devices attached\\nABC device model:Pixel_8\\n'");
    assert_eq!(fixture.backend.list_devices().unwrap()[0].model, "Pixel 8");
}

#[test]
fn output_directory_respects_device_save_preferences() {
    let fixture = Fixture::new();
    let global = fixture.root.join("screenshots");
    let device = fixture.root.join("device screenshots");
    fixture
        .backend
        .save_profile(
            "ABC",
            None,
            serde_json::from_value(serde_json::json!({ "saveDir": device })).unwrap(),
        )
        .unwrap();
    assert_eq!(fixture.backend.output_dir(None).unwrap(), global);
    assert_eq!(fixture.backend.output_dir(Some("ABC")).unwrap(), device);
    assert!(device.is_dir());
    assert_eq!(fixture.backend.output_dir(Some("other")).unwrap(), global);
}

#[cfg(unix)]
#[test]
fn saves_binary_screenshots_without_overwriting_other_files() {
    let fixture = Fixture::new();
    fixture.tool(
        "adb",
        "test \"$3\" = exec-out || exit 2\nprintf '\\211PNG\\r\\n\\032\\nraw\\000bytes'",
    );
    let first = fixture.backend.screenshot("test:5555").unwrap();
    let second = fixture.backend.screenshot("test:5555").unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read(first).unwrap(), b"\x89PNG\r\n\x1a\nraw\0bytes");
    assert!(Path::new(&second).starts_with(fixture.root.join("screenshots")));
}

#[cfg(unix)]
#[test]
fn rejects_failed_screenshots_and_zero_exit_code_connection_errors() {
    let fixture = Fixture::new();
    fixture.tool("adb", "printf 'failed to connect to device'");
    assert!(fixture.backend.connect("127.0.0.1", 5555).is_err());
    assert!(fixture.backend.screenshot("ABC").is_err());
    assert!(!fixture.root.join("screenshots").exists());
    assert!(fixture.backend.pair("127.0.0.1", 12345, "123456").is_err());
    assert!(fixture.backend.pair("127.0.0.1", 12345, "bad").is_err());
}

#[cfg(unix)]
#[test]
fn projection_icon_is_branded_with_bundled_and_custom_scrcpy() {
    for custom in [false, true] {
        let fixture = Fixture::new();
        fixture.tool("adb", "exit 0");
        fixture.tool(
            "scrcpy",
            "printf 'ICON_DIR=%s\\nSERVER=%s\\n' \"$SCRCPY_ICON_DIR\" \"$SCRCPY_SERVER_PATH\"\nexit 1",
        );
        let mut settings = fixture.backend.settings().unwrap();
        settings
            .environment
            .insert("SCRCPY_SERVER_PATH".into(), "custom-server".into());
        if custom {
            let directory = fixture.root.join("custom tools");
            fs::create_dir(&directory).unwrap();
            let tool = directory.join("scrcpy");
            fs::rename(fixture.backend.tools_dir.join("scrcpy"), &tool).unwrap();
            settings.scrcpy_path = display_path(tool);
        }
        fixture.backend.save_settings(settings).unwrap();
        let icon = format!("ICON_DIR={}", fixture.backend.tools_dir.display());
        let server = if custom {
            "SERVER=custom-server".to_owned()
        } else {
            format!(
                "SERVER={}",
                fixture.backend.tools_dir.join("scrcpy-server").display()
            )
        };
        fixture.backend.start_mirror("ABC").unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let sessions = fixture.backend.sessions().unwrap();
            let logs = &sessions[0].logs;
            if logs.iter().any(|line| line == &icon) && logs.iter().any(|line| line == &server) {
                break;
            }
            assert!(Instant::now() < deadline, "{logs:?}");
            thread::sleep(Duration::from_millis(20));
        }
        let recording = fixture
            .backend
            .start_recording(recording_request("ABC"))
            .unwrap();
        let result = wait_recording(&fixture.backend, &recording.id, "error");
        assert!(result.logs.iter().any(|line| line == &icon), "{result:?}");
        assert!(result.logs.iter().any(|line| line == &server), "{result:?}");
    }
}

#[cfg(unix)]
#[test]
fn owns_and_stops_mirror_processes() {
    let fixture = Fixture::new();
    fixture.tool("adb", "exit 0");
    fixture.tool(
        "scrcpy",
        "printf '[server] INFO: Device: test\\n'\nexec sleep 30",
    );
    fixture.backend.start_mirror("ABC").unwrap();
    assert!(fixture.backend.start_mirror("ABC").is_err());
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if fixture.backend.sessions().unwrap()[0].status == "running" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "scrcpy did not become ready: {}",
            fixture.backend.sessions().unwrap()[0].logs.join("\n")
        );
        thread::sleep(Duration::from_millis(20));
    }
    fixture.backend.stop_mirror("ABC").unwrap();
    let info = fixture.backend.sessions().unwrap();
    assert_eq!(info[0].status, "stopped");
    assert!(info[0].logs.iter().any(|line| line.contains("Device:")));
    fixture.backend.stop_mirror("ABC").unwrap();
}

#[cfg(unix)]
#[test]
fn native_mirror_reports_first_frame_and_stops_on_stdin_close() {
    let fixture = Fixture::new();
    let mut log = ProcessLog {
        native_mirror: true,
        ..ProcessLog::default()
    };
    log.push_line("[server] INFO: Device: test".into());
    assert!(!log.ready);
    let mut command = tool_command(Path::new("/bin/sh"));
    let closed = fixture.backend.tools_dir.join("native-mirror-closed");
    command.args([
        "-c",
        "printf 'RSCRCPY_READY\\n'; read -r input || touch \"$1\"",
        "sh",
    ]);
    command.arg(&closed);
    fixture
        .backend
        .spawn_mirror_process("ABC", "ABC", command, true)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while fixture.backend.sessions().unwrap()[0].status != "running" {
        assert!(
            Instant::now() < deadline,
            "native mirror did not become ready"
        );
        thread::sleep(Duration::from_millis(20));
    }
    fixture.backend.stop_mirror("ABC").unwrap();
    assert!(closed.is_file());
    assert_eq!(fixture.backend.sessions().unwrap()[0].status, "stopped");
}

#[cfg(unix)]
#[test]
fn timeout_also_closes_inherited_output_pipes() {
    let mut command = tool_command(Path::new("/bin/sh"));
    command.args(["-c", "sleep 30"]);
    let started = Instant::now();
    assert!(run_output(&mut command, Duration::from_millis(60))
        .unwrap_err()
        .contains("超时"));
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[cfg(unix)]
#[test]
fn disconnects_mdns_devices_without_touching_usb_devices() {
    let fixture = Fixture::new();
    fixture.tool("adb", "test \"$1\" = disconnect || exit 2");
    assert!(fixture.backend.disconnect("USB123").is_err());
    fixture
        .backend
        .disconnect("adb-phone._adb-tls-connect._tcp")
        .unwrap();
}

#[test]
#[ignore = "Requires an authorized Android device and ESCRCPY_SMOKE_SERIAL / ESCRCPY_SMOKE_TOOLS"]
fn real_device_smoke() {
    let fixture = Fixture::new();
    let serial = env::var("ESCRCPY_SMOKE_SERIAL").expect("set ESCRCPY_SMOKE_SERIAL");
    let tools = PathBuf::from(env::var("ESCRCPY_SMOKE_TOOLS").expect("set ESCRCPY_SMOKE_TOOLS"));
    let backend = Backend::new(
        fixture.root.join("live-config"),
        tools,
        fixture.root.join("live-screenshots"),
    )
    .unwrap();
    let mut settings = backend.settings().unwrap();
    settings.audio = false;
    backend.save_settings(settings).unwrap();
    let devices = backend.list_devices().unwrap();
    assert!(devices
        .iter()
        .any(|device| device.serial == serial && device.status == "device"));
    let screenshot = backend.screenshot(&serial).unwrap();
    assert!(fs::metadata(screenshot).unwrap().len() > 100);
    backend.start_mirror(&serial).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let sessions = backend.sessions().unwrap();
        if sessions[0].status == "running" {
            break;
        }
        if sessions[0].status == "error" || Instant::now() > deadline {
            backend.shutdown();
            panic!("scrcpy failed: {}", sessions[0].logs.join("\n"));
        }
        thread::sleep(Duration::from_millis(100));
    }
    thread::sleep(Duration::from_secs(1));
    assert_eq!(backend.sessions().unwrap()[0].status, "running");
    backend.stop_mirror(&serial).unwrap();
    assert_eq!(backend.sessions().unwrap()[0].status, "stopped");
}

#[test]
#[ignore = "Requires authorized Android device and ESCRCPY_SMOKE_SERIAL / TOOLS / APK"]
fn real_device_workspace() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let fixture = Fixture::new();
    let serial = env::var("ESCRCPY_SMOKE_SERIAL").unwrap();
    let tools = PathBuf::from(env::var("ESCRCPY_SMOKE_TOOLS").unwrap());
    let apk = env::var("ESCRCPY_SMOKE_APK").unwrap();
    let backend = Arc::new(
        Backend::new(
            fixture.root.join("live"),
            tools,
            fixture.root.join("pictures"),
        )
        .unwrap(),
    );
    let package = "io.github.escrcpy.rebuild.smoketest";
    assert!(
        backend
            .device_output(&serial, &format!("pm list packages {package}"), 10)
            .unwrap()
            .is_empty(),
        "Smoke package already exists; refusing to replace it"
    );
    let remote = format!("/sdcard/Download/escrcpy-smoke-{}", std::process::id());
    struct Cleanup {
        backend: Arc<Backend>,
        serial: String,
        remote: String,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.backend.shutdown();
            let _ = self.backend.device_output(
                &self.serial,
                &format!(
                    "rm -rf -- {}; pm uninstall io.github.escrcpy.rebuild.smoketest",
                    devices::quote(&self.remote)
                ),
                30,
            );
        }
    }
    let _cleanup = Cleanup {
        backend: Arc::clone(&backend),
        serial: serial.clone(),
        remote: remote.clone(),
    };
    let details = backend.device_details(&serial).unwrap();
    assert!(!details.android_version.is_empty());
    println!("Device details: Android {}", details.android_version);
    backend
        .file_action(FileRequest {
            serial: serial.clone(),
            action: "mkdir".into(),
            paths: vec![remote.clone()],
            target: None,
        })
        .unwrap();
    let source = fixture.root.join("source");
    fs::create_dir_all(source.join("empty")).unwrap();
    let filename = "测试 'quoted';$.txt";
    fs::write(source.join(filename), "original\n你好\n").unwrap();
    let task = |direction: &str, sources: Vec<String>, destination: String| {
        let (tx, rx) = std::sync::mpsc::channel();
        let output = Channel::new(move |body| {
            if let InvokeResponseBody::Json(json) = body {
                let _ = tx.send(serde_json::from_str::<Value>(&json).unwrap());
            }
            Ok(())
        });
        backend
            .start_transfer(
                TransferRequest {
                    serial: serial.clone(),
                    direction: direction.into(),
                    sources,
                    destination,
                    overwrite: false,
                },
                output,
            )
            .unwrap();
        loop {
            let event = rx.recv_timeout(Duration::from_secs(90)).unwrap();
            if ["completed", "error", "cancelled"].contains(&event["status"].as_str().unwrap_or(""))
            {
                assert_eq!(event["status"], "completed", "{event}");
                break;
            }
        }
    };
    task("upload", vec![display_path(source)], remote.clone());
    let text_path = format!("{remote}/source/{filename}");
    assert_eq!(
        backend
            .list_files(&serial, &format!("{remote}/source"))
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        backend.read_text(&serial, &text_path).unwrap(),
        "original\n你好\n"
    );
    backend
        .write_text(
            &serial,
            &text_path,
            "edited\n真机验证\n",
            "original\n你好\n",
        )
        .unwrap();
    assert!(backend
        .write_text(&serial, &text_path, "bad", "stale")
        .is_err());
    let renamed = format!("{remote}/source/renamed.txt");
    backend
        .file_action(FileRequest {
            serial: serial.clone(),
            action: "rename".into(),
            paths: vec![text_path],
            target: Some(renamed.clone()),
        })
        .unwrap();
    backend
        .file_action(FileRequest {
            serial: serial.clone(),
            action: "copy".into(),
            paths: vec![renamed],
            target: Some(remote.clone()),
        })
        .unwrap();
    let download = fixture.root.join("download");
    task(
        "download",
        vec![format!("{remote}/source")],
        display_path(download.clone()),
    );
    assert_eq!(
        fs::read_to_string(download.join("source/renamed.txt")).unwrap(),
        "edited\n真机验证\n"
    );
    assert!(download.join("source/empty").is_dir());
    println!("Files: recursive upload/download, Unicode/quotes, edit conflict, rename/copy passed");
    let (tx, rx) = std::sync::mpsc::channel();
    let output = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            let _ = tx.send(serde_json::from_str::<Value>(&json).unwrap());
        }
        Ok(())
    });
    let id = backend
        .open_terminal(Some(serial.clone()), 80, 24, output)
        .unwrap();
    backend.resize_terminal(&id, 100, 30).unwrap();
    let mut bytes = Vec::new();
    while !bytes.contains(&b'$') && !bytes.contains(&b'#') {
        let event = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert_ne!(event["type"], "exit", "{event}");
        if let Some(data) = event["bytes"].as_array() {
            bytes.extend(data.iter().map(|v| v.as_u64().unwrap() as u8));
        }
    }
    backend
        .write_terminal(&id, "printf 'DEVICE_%s\\n' 'PTY_WORKS'; exit\n")
        .unwrap();
    loop {
        let event = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        if event["type"] == "exit" {
            break;
        }
        if let Some(data) = event["bytes"].as_array() {
            bytes.extend(data.iter().map(|v| v.as_u64().unwrap() as u8));
        }
    }
    assert!(String::from_utf8_lossy(&bytes).contains("DEVICE_PTY_WORKS"));
    println!("Device PTY: input, resize and exit passed");
    task("install", vec![apk], String::new());
    let apps = backend.list_apps(&serial).unwrap();
    let app = apps
        .iter()
        .find(|a| a.package == package)
        .expect("Installed app absent from launcher list");
    println!(
        "Apps: installed test APK, listed {} launcher activities; label = {}",
        apps.len(),
        app.label
    );
    let request = LaunchRequest {
        serial: serial.clone(),
        package: package.into(),
        user: 0,
        activity: app.activity.clone(),
        new_display: false,
        landscape: true,
    };
    backend.launch_app(request.clone()).unwrap();
    let mut settings = backend.settings().unwrap();
    settings.audio = false;
    backend.save_settings(settings).unwrap();
    backend
        .launch_app(LaunchRequest {
            new_display: true,
            ..request
        })
        .unwrap();
    let session_id = format!("{serial}/{package}@0");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let sessions = backend.sessions().unwrap();
        let session = sessions.iter().find(|s| s.id == session_id).unwrap();
        assert!(
            session.status != "error" && Instant::now() < deadline,
            "{}",
            session.logs.join("\n")
        );
        if session.logs.iter().any(|l| l.contains("New display:")) && session.status == "running" {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    thread::sleep(Duration::from_secs(2));
    assert_eq!(
        backend
            .sessions()
            .unwrap()
            .iter()
            .find(|s| s.id == session_id)
            .unwrap()
            .status,
        "running"
    );
    backend.stop_mirror(&session_id).unwrap();
    println!("App launch: phone and independent virtual display passed");
}

#[test]
#[ignore = "Requires authorized USB Android device on reachable Wi-Fi; temporarily enables TCP/IP ADB"]
fn real_device_wireless() {
    let fixture = Fixture::new();
    let serial = env::var("ESCRCPY_SMOKE_SERIAL").unwrap();
    let tools = PathBuf::from(env::var("ESCRCPY_SMOKE_TOOLS").unwrap());
    let backend = Backend::new(
        fixture.root.join("wireless"),
        tools,
        fixture.root.join("pictures"),
    )
    .unwrap();
    let raw = backend
        .device_output(&serial, "ip -o -4 addr show wlan0", 10)
        .unwrap();
    let text = String::from_utf8_lossy(&raw);
    let host = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find_map(|w| (w[0] == "inet").then(|| w[1].split('/').next().unwrap().to_owned()))
        .unwrap();
    let address = format!("{host}:5555");
    struct Restore<'a> {
        backend: &'a Backend,
        serial: &'a str,
        address: &'a str,
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            self.backend.shutdown();
            for target in [self.address, self.serial] {
                let mut command = self.backend.adb_command().unwrap();
                command.args(["-s", target, "usb"]);
                let _ = run_output(&mut command, Duration::from_secs(10));
            }
            let _ = self.backend.disconnect(self.address);
        }
    }
    let _restore = Restore {
        backend: &backend,
        serial: &serial,
        address: &address,
    };
    println!(
        "Wireless connect: {}",
        backend.enable_wireless(&serial).unwrap()
    );
    assert!(backend
        .list_devices()
        .unwrap()
        .iter()
        .any(|d| d.serial == address && d.status == "device"));
    assert!(backend.preview_device(&address).unwrap().len() > 100);
    backend.start_mirror(&address).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let sessions = backend.sessions().unwrap();
        let session = &sessions[0];
        assert!(
            session.status != "error" && Instant::now() < deadline,
            "{}",
            session.logs.join("\n")
        );
        if session.status == "running" {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    backend.stop_mirror(&address).unwrap();
    println!("Wireless enumeration, screenshot and mirroring passed; restoring USB");
}

#[cfg(unix)]
#[test]
fn app_launch_reports_android_errors_even_when_adb_exits_zero() {
    let fixture = Fixture::new();
    fixture.tool(
        "adb",
        "printf 'Error type 3\nError: Activity class does not exist\n'",
    );
    let error = fixture
        .backend
        .launch_app(LaunchRequest {
            serial: "ABC".into(),
            package: "org.example".into(),
            user: 0,
            activity: "org.example/.Missing".into(),
            new_display: false,
            landscape: false,
        })
        .unwrap_err();
    assert!(error.contains("Activity class does not exist"));
}

#[test]
fn closing_a_terminal_succeeds_before_and_after_exit() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let fixture = Fixture::new();
    let backend = Arc::new(
        Backend::new(
            fixture.root.join("close-terminal"),
            fixture.backend.tools_dir.clone(),
            fixture.root.join("pictures"),
        )
        .unwrap(),
    );
    for exit_first in [false, true] {
        let (tx, rx) = std::sync::mpsc::channel();
        let output = Channel::new(move |body| {
            if let InvokeResponseBody::Json(json) = body {
                let _ = tx.send(serde_json::from_str::<Value>(&json).unwrap());
            }
            Ok(())
        });
        let id = backend.open_terminal(None, 80, 24, output).unwrap();
        if exit_first {
            backend.write_terminal(&id, "exit\r").unwrap();
        } else {
            backend.close_terminal(&id).unwrap();
        }
        while rx.recv_timeout(Duration::from_secs(8)).unwrap()["type"] != "exit" {}
        backend.close_terminal(&id).unwrap();
        backend.close_terminal(&id).unwrap();
        assert!(backend.terminals.lock().unwrap().is_empty());
    }
}

#[cfg(unix)]
#[test]
fn closing_a_pty_terminates_foreground_jobs() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let fixture = Fixture::new();
    let backend = Arc::new(
        Backend::new(
            fixture.root.join("close-pty"),
            fixture.backend.tools_dir.clone(),
            fixture.root.join("pictures"),
        )
        .unwrap(),
    );
    let marker = fixture.root.join("job.pid");
    let (tx, rx) = std::sync::mpsc::channel();
    let output = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            let _ = tx.send(serde_json::from_str::<Value>(&json).unwrap());
        }
        Ok(())
    });
    let id = backend.open_terminal(None, 80, 24, output).unwrap();
    backend
        .write_terminal(
            &id,
            &format!(
                "sh -c 'echo $$ > \"{}\"; exec sleep 60'\n",
                marker.display()
            ),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while !marker.exists() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
    }
    let pid = fs::read_to_string(marker).unwrap().trim().to_owned();
    backend.close_terminal(&id).unwrap();
    loop {
        if rx.recv_timeout(Duration::from_secs(5)).unwrap()["type"] == "exit" {
            break;
        }
    }
    assert!(
        !Command::new("/bin/kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success(),
        "Foreground child survived closing the PTY"
    );
}
