use super::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDetails {
    pub physical_serial: String,
    pub android_version: String,
    pub battery: String,
    pub manufacturer: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryService {
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidApp {
    pub package: String,
    pub label: String,
    pub user: u32,
    pub activity: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRequest {
    pub serial: String,
    pub package: String,
    pub user: u32,
    pub activity: String,
    pub new_display: bool,
    pub landscape: bool,
}

pub(super) fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(super) fn validate_app_key(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 300
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._@$-".contains(&b))
    {
        return Err("应用标识无效。".into());
    }
    Ok(())
}

impl Backend {
    pub(super) fn device_output(
        &self,
        serial: &str,
        script: &str,
        timeout: u64,
    ) -> Result<Vec<u8>> {
        validate_serial(serial)?;
        let mut command = self.adb_command()?;
        command.args(["-s", serial, "shell", script]);
        run_output(&mut command, Duration::from_secs(timeout))
    }

    pub(super) fn remember_devices(&self, current: Vec<Device>) -> Result<Vec<Device>> {
        let mut config = self.configuration()?;
        let mut changed = false;
        let online: Vec<_> = current.iter().map(|d| d.serial.clone()).collect();
        for mut device in current {
            if let Some(old) = config.devices.get(&device.serial) {
                device.remark = old.remark.clone();
                device.physical_serial = old.physical_serial.clone();
            }
            if config.devices.get(&device.serial) != Some(&device) {
                changed = true;
            }
            config.devices.insert(device.serial.clone(), device);
        }
        // Persist only inventory changes; polling must not write the same JSON every three seconds.
        for device in config.devices.values_mut() {
            if !online.contains(&device.serial) && device.status != "offline" {
                device.status = "offline".into();
                changed = true;
            }
        }
        if changed {
            let devices = config.devices.clone();
            self.update_config(|config| {
                for (serial, mut device) in devices {
                    if let Some(previous) = config.devices.get(&serial) {
                        device.remark = previous.remark.clone();
                        device.physical_serial = previous.physical_serial.clone();
                    }
                    config.devices.insert(serial, device);
                }
                Ok(())
            })?;
        }
        let mut list: Vec<_> = config.devices.into_values().collect();
        list.sort_by_key(|d| (d.status != "device", d.serial.clone()));
        Ok(list)
    }

    pub fn set_remark(&self, serial: &str, remark: String) -> Result<()> {
        if remark.chars().count() > 100 {
            return Err("备注不能超过 100 字。".into());
        }
        self.update_config(|config| {
            config
                .devices
                .get_mut(serial)
                .ok_or("设备记录不存在")?
                .remark = remark;
            Ok(())
        })
    }

    pub fn forget_device(&self, serial: &str, migrate_to: Option<&str>) -> Result<()> {
        if self
            .configuration()?
            .devices
            .get(serial)
            .is_some_and(|d| d.status != "offline")
        {
            return Err("请先断开设备再删除历史记录。".into());
        }
        self.update_config(|config| {
            if let Some(target) = migrate_to {
                if !config.devices.contains_key(target) || target == serial {
                    return Err("迁移目标无效。".into());
                }
                if let Some(profile) = config.profiles.get(serial).cloned() {
                    config
                        .profiles
                        .entry(target.into())
                        .or_default()
                        .extend(profile);
                }
                let prefix = format!("{serial}/");
                let apps: Vec<_> = config
                    .app_profiles
                    .iter()
                    .filter_map(|(key, profile)| {
                        key.strip_prefix(&prefix)
                            .map(|app| (app.to_owned(), profile.clone()))
                    })
                    .collect();
                for (app, profile) in apps {
                    config
                        .app_profiles
                        .entry(format!("{target}/{app}"))
                        .or_default()
                        .extend(profile);
                }
                for paths in [&mut config.favorites, &mut config.recent_paths] {
                    if let Some(source) = paths.get(serial).cloned() {
                        let destination = paths.entry(target.into()).or_default();
                        for path in source {
                            if !destination.contains(&path) {
                                destination.push(path);
                            }
                        }
                    }
                }
                if let Some(source) = config.devices.get(serial).cloned() {
                    if let Some(target) = config.devices.get_mut(target) {
                        if target.remark.is_empty() {
                            target.remark = source.remark;
                        }
                    }
                }
            }
            config.devices.remove(serial);
            config.profiles.remove(serial);
            config
                .app_profiles
                .retain(|key, _| !key.starts_with(&format!("{serial}/")));
            config.favorites.remove(serial);
            config.recent_paths.remove(serial);
            Ok(())
        })
    }

    pub fn device_details(&self, serial: &str) -> Result<DeviceDetails> {
        let raw = self.device_output(serial, "getprop ro.serialno; getprop ro.build.version.release; getprop ro.product.manufacturer; dumpsys battery", 12)?;
        let text = String::from_utf8_lossy(&raw);
        let mut lines = text.lines();
        let details = DeviceDetails {
            physical_serial: lines.next().unwrap_or("").trim().into(),
            android_version: lines.next().unwrap_or("").trim().into(),
            manufacturer: lines.next().unwrap_or("").trim().into(),
            battery: lines
                .find_map(|l| l.trim().strip_prefix("level:"))
                .unwrap_or("未知")
                .trim()
                .into(),
        };
        self.update_config(|config| {
            if let Some(device) = config.devices.get_mut(serial) {
                device.physical_serial = details.physical_serial.clone();
            }
            Ok(())
        })?;
        Ok(details)
    }

    pub fn preview_device(&self, serial: &str) -> Result<Vec<u8>> {
        validate_serial(serial)?;
        let mut command = self.adb_command()?;
        command.args(["-s", serial, "exec-out", "screencap", "-p"]);
        let png = run_output(&mut command, Duration::from_secs(20))?;
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("设备未返回有效截图。".into());
        }
        Ok(png)
    }

    pub fn enable_wireless(&self, serial: &str) -> Result<String> {
        let bytes = self.device_output(serial, "ip -o -4 addr show wlan0", 8)?;
        let text = String::from_utf8_lossy(&bytes);
        let host = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .windows(2)
            .find_map(|w| (w[0] == "inet").then(|| w[1].split('/').next().unwrap_or("").to_owned()))
            .ok_or("未找到 Wi-Fi 地址，请确认手机已连接 Wi-Fi。")?;
        endpoint(&host, 5555)?;
        let mut command = self.adb_command()?;
        command.args(["-s", serial, "tcpip", "5555"]);
        run_output(&mut command, Duration::from_secs(12))?;
        let mut last = String::new();
        for _ in 0..8 {
            thread::sleep(Duration::from_millis(500));
            match self.connect(&host, 5555) {
                Ok(message) => return Ok(message),
                Err(error) => last = error,
            }
        }
        let mut restore = self.adb_command()?;
        restore.args(["-s", serial, "usb"]);
        let restored = run_output(&mut restore, Duration::from_secs(12)).is_ok();
        Err(format!(
            "无线连接失败：{last}。{}",
            if restored {
                "已恢复 USB 模式"
            } else {
                "恢复 USB 失败，请重新插拔设备并检查调试模式"
            }
        ))
    }

    pub fn discover_services(&self) -> Result<Vec<DiscoveryService>> {
        let mut command = self.adb_command()?;
        command.args(["mdns", "services"]);
        let output = run_output(&mut command, Duration::from_secs(10))?;
        Ok(parse_services(&String::from_utf8_lossy(&output)))
    }

    pub fn pair_service(&self, host: &str, port: u16, password: &str) -> Result<String> {
        if password.len() < 6
            || password.len() > 64
            || !password.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err("二维码配对密码无效。".into());
        }
        let address = endpoint(host, port)?;
        let mut command = self.adb_command()?;
        command.args(["pair", &address, password]);
        let raw = run_output(&mut command, Duration::from_secs(20))?;
        let result = String::from_utf8_lossy(&raw).into_owned();
        if !result.to_lowercase().contains("successfully paired") {
            return Err(result);
        }
        Ok(result)
    }

    pub fn control_device(&self, serial: &str, action: &str) -> Result<()> {
        let script = match action {
            "back" => "input keyevent 4", "home" => "input keyevent 3", "recent" => "input keyevent 187",
            "notification" => "cmd statusbar expand-notifications", "power" => "input keyevent 26", "screenOff" => "input keyevent 223",
            "volumeUp" => "input keyevent 24", "volumeDown" => "input keyevent 25", "mute" => "input keyevent 164",
            "rotatePortrait" => "settings put system accelerometer_rotation 0 && settings put system user_rotation 0",
            "rotateLandscape" => "settings put system accelerometer_rotation 0 && settings put system user_rotation 1",
            "reboot" => "reboot", _ => return Err("未知设备操作。".into()),
        };
        self.device_output(serial, script, 12)?;
        Ok(())
    }

    pub fn list_apps(&self, serial: &str) -> Result<Vec<AndroidApp>> {
        let raw = self.device_output(serial, "pm list users", 12)?;
        let mut users = vec![0];
        for line in String::from_utf8_lossy(&raw).lines() {
            if let Some(id) = line
                .split("UserInfo{")
                .nth(1)
                .and_then(|v| v.split(':').next())
                .and_then(|v| v.parse::<u32>().ok())
            {
                if !users.contains(&id) {
                    users.push(id);
                }
            }
        }
        let mut apps = Vec::new();
        for user in users {
            let bytes = self.device_output(serial, &format!("cmd package query-activities --brief --components --user {user} -a android.intent.action.MAIN -c android.intent.category.LAUNCHER"), 20)?;
            for line in String::from_utf8_lossy(&bytes).lines().map(str::trim) {
                if let Some((package, _)) = line.split_once('/') {
                    if validate_app_key(package).is_ok() && !line.chars().any(char::is_whitespace) {
                        apps.push(AndroidApp {
                            package: package.into(),
                            label: package.into(),
                            activity: line.into(),
                            user,
                        });
                    }
                }
            }
        }
        apps.sort_by_key(|app| (app.user, app.package.clone()));
        apps.dedup_by(|a, b| a.user == b.user && a.activity == b.activity);
        let settings = self.settings()?;
        if let Some(scrcpy) = self.find_tool("scrcpy", &settings.scrcpy_path) {
            let mut command = tool_command(&scrcpy);
            command.envs(&settings.environment);
            command.args(["--serial", serial, "--list-apps"]);
            if let Some(adb) = self.find_tool("adb", &settings.adb_path) {
                command.env("ADB", adb);
            }
            if scrcpy.parent() == Some(self.tools_dir.as_path()) {
                command.env("SCRCPY_SERVER_PATH", self.tools_dir.join("scrcpy-server"));
            }
            if let Ok(bytes) = run_output(&mut command, Duration::from_secs(30)) {
                for line in String::from_utf8_lossy(&bytes)
                    .lines()
                    .filter(|l| l.starts_with(" * ") || l.starts_with(" - "))
                {
                    if let Some((label, package)) = line[3..].trim().rsplit_once(' ') {
                        for app in apps.iter_mut().filter(|a| a.package == package.trim()) {
                            app.label = label.trim().into();
                        }
                    }
                }
            }
        }
        Ok(apps)
    }

    pub fn launch_app(&self, request: LaunchRequest) -> Result<()> {
        validate_serial(&request.serial)?;
        validate_app_key(&request.package)?;
        if request
            .activity
            .split_once('/')
            .is_none_or(|(package, activity)| {
                package != request.package
                    || activity.is_empty()
                    || !activity
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._$".contains(&b))
            })
        {
            return Err("应用 Activity 无效。".into());
        }
        let key = format!("{}@{}", request.package, request.user);
        let settings = self.effective_settings(&request.serial, Some(&key))?;
        validate_settings(&settings)?;
        if !request.new_display {
            let output = self.device_output(
                &request.serial,
                &format!(
                    "am start --user {} -n {}",
                    request.user,
                    quote(&request.activity)
                ),
                15,
            )?;
            check_activity_output(&output)?;
            return Ok(());
        }
        let mut args = mirror_args(&request.serial, &settings);
        for key in [
            "--new-display",
            "--display-ime-policy",
            "--flex-display",
            "--no-vd-destroy-content",
        ] {
            if let Some(value) = settings.scrcpy_options.get(key) {
                match value {
                    Value::Bool(true) => args.push(key.into()),
                    Value::String(value) if !value.is_empty() => {
                        args.push(format!("{key}={value}"))
                    }
                    _ => {}
                }
            }
        }
        if !args.iter().any(|arg| arg.starts_with("--new-display")) {
            args.push(
                if request.landscape {
                    "--new-display=1920x1080"
                } else {
                    "--new-display=1080x1920"
                }
                .into(),
            );
        }
        if request.user == 0 {
            args.push(format!("--start-app={}", request.package));
        }
        let session_key = format!("{}/{}", request.serial, key);
        self.spawn_session(&session_key, &request.serial, args, &settings)?;
        if request.user != 0 {
            let deadline = Instant::now() + Duration::from_secs(25);
            loop {
                let logs = self.sessions()?;
                let session = logs
                    .iter()
                    .find(|s| s.id == session_key)
                    .ok_or("应用投屏已退出")?;
                let display_id = session
                    .logs
                    .iter()
                    .filter(|line| line.contains("New display:"))
                    .find_map(|line| {
                        line.split("(id=")
                            .nth(1)
                            .and_then(|s| s.split(')').next())
                            .and_then(|id| id.parse::<u32>().ok())
                    });
                if let Some(display) = display_id {
                    let result = self
                        .device_output(
                            &request.serial,
                            &format!(
                                "am start --user {} --display {display} -n {}",
                                request.user,
                                quote(&request.activity)
                            ),
                            15,
                        )
                        .and_then(|output| check_activity_output(&output));
                    if let Err(error) = result {
                        let _ = self.stop_mirror(&session_key);
                        return Err(error);
                    }
                    break;
                }
                if session.status == "error" || Instant::now() > deadline {
                    let _ = self.stop_mirror(&session_key);
                    return Err(format!("未能创建应用显示器：{}", session.logs.join("\n")));
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        Ok(())
    }
}

fn check_activity_output(output: &[u8]) -> Result<()> {
    let text = String::from_utf8_lossy(output);
    if text
        .lines()
        .any(|line| line.trim_start().starts_with("Error") || line.contains("Exception"))
    {
        return Err(text.trim().into());
    }
    Ok(())
}

fn parse_services(text: &str) -> Vec<DiscoveryService> {
    text.lines()
        .filter_map(|line| {
            let parts: Vec<_> = line.split_whitespace().collect();
            if parts.len() < 3 || !parts[1].starts_with("_adb") {
                return None;
            }
            let (host, port) = parts[2].rsplit_once(':')?;
            let port = port.parse().ok()?;
            endpoint(host, port).ok()?;
            Some(DiscoveryService {
                name: parts[0].trim_end_matches('.').into(),
                kind: if parts[1].contains("pairing") {
                    "pair"
                } else {
                    "connect"
                }
                .into(),
                host: host.trim_matches(['[', ']']).into(),
                port,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_remote_paths_and_parses_mdns() {
        assert_eq!(quote("/a'b;$(reboot)"), "'/a'\\''b;$(reboot)'");
        let services = parse_services("List of discovered mdns services\nphone _adb-tls-connect._tcp 192.168.1.2:4321\nqr _adb-tls-pairing._tcp [::1]:1234\nbad _adb-tls-connect._tcp x;reboot:1");
        assert_eq!(services.len(), 2);
        assert_eq!(services[1].kind, "pair");
    }
}
