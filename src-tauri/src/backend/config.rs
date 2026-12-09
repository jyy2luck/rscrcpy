use super::*;

pub type Profile = Map<String, Value>;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Configuration {
    #[serde(flatten)]
    pub settings: Settings,
    pub devices: BTreeMap<String, Device>,
    pub profiles: BTreeMap<String, Profile>,
    pub app_profiles: BTreeMap<String, Profile>,
    pub control_order: Vec<String>,
    pub favorites: BTreeMap<String, Vec<String>>,
    pub recent_paths: BTreeMap<String, Vec<String>>,
}

impl Backend {
    pub fn configuration(&self) -> Result<Configuration> {
        self.config
            .lock()
            .map(|c| c.clone())
            .map_err(|e| e.to_string())
    }

    pub(super) fn update_config(
        &self,
        change: impl FnOnce(&mut Configuration) -> Result<()>,
    ) -> Result<()> {
        let mut current = self.config.lock().map_err(|e| e.to_string())?;
        let mut next = current.clone();
        change(&mut next)?;
        let directory = self.config_path.parent().ok_or("配置路径无效")?;
        let mut temporary =
            tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&mut temporary, &next).map_err(|e| e.to_string())?;
        temporary.as_file().sync_all().map_err(|e| e.to_string())?;
        temporary
            .persist(&self.config_path)
            .map_err(|e| format!("无法保存配置：{e}"))?;
        *current = next;
        Ok(())
    }

    pub fn effective_settings(&self, serial: &str, app: Option<&str>) -> Result<Settings> {
        let config = self.configuration()?;
        let mut value = serde_json::to_value(config.settings).map_err(|e| e.to_string())?;
        if let Some(profile) = config.profiles.get(serial) {
            merge_profile(&mut value, profile);
        }
        if let Some(profile) =
            app.and_then(|app| config.app_profiles.get(&format!("{serial}/{app}")))
        {
            merge_profile(&mut value, profile);
        }
        serde_json::from_value(value).map_err(|e| e.to_string())
    }

    pub fn save_profile(
        &self,
        serial: &str,
        app: Option<&str>,
        profile: Profile,
    ) -> Result<Bootstrap> {
        validate_serial(serial)?;
        validate_profile(&profile)?;
        let mut effective = serde_json::to_value(if app.is_some() {
            self.effective_settings(serial, None)?
        } else {
            self.settings()?
        })
        .map_err(|e| e.to_string())?;
        merge_profile(&mut effective, &profile);
        validate_settings(&serde_json::from_value(effective).map_err(|e| e.to_string())?)?;
        self.update_config(|config| {
            if let Some(app) = app {
                devices::validate_app_key(app)?;
                config
                    .app_profiles
                    .insert(format!("{serial}/{app}"), profile);
            } else {
                config.profiles.insert(serial.into(), profile);
            }
            Ok(())
        })?;
        self.bootstrap()
    }

    pub fn reset_profile(&self, serial: Option<&str>, app: Option<&str>) -> Result<Bootstrap> {
        self.update_config(|config| {
            if let Some(serial) = serial {
                if let Some(app) = app {
                    config.app_profiles.remove(&format!("{serial}/{app}"));
                } else {
                    config.profiles.remove(serial);
                }
            } else {
                config.settings = Settings {
                    save_dir: display_path(self.default_save_dir.clone()),
                    max_size: 1920,
                    max_fps: 60,
                    bitrate_mbps: 8,
                    audio: true,
                    concurrency: 5,
                    ..Settings::default()
                };
            }
            Ok(())
        })?;
        self.bootstrap()
    }

    pub fn save_control_order(&self, order: Vec<String>) -> Result<()> {
        const ACTIONS: &[&str] = &[
            "back",
            "home",
            "recent",
            "notification",
            "power",
            "screenOff",
            "rotatePortrait",
            "rotateLandscape",
            "volumeUp",
            "volumeDown",
            "mute",
            "screenshot",
            "record",
            "apps",
            "install",
            "files",
            "terminal",
            "reboot",
        ];
        if order.len() != ACTIONS.len()
            || ACTIONS
                .iter()
                .any(|id| order.iter().filter(|v| v.as_str() == *id).count() != 1)
        {
            return Err("控制栏必须包含每项操作且不能重复。".into());
        }
        self.update_config(|config| {
            config.control_order = order;
            Ok(())
        })
    }

    pub fn save_paths(&self, serial: &str, path: &str, favorite: Option<bool>) -> Result<()> {
        validate_serial(serial)?;
        let path = files::remote_path(path)?;
        self.update_config(|config| {
            let paths = if let Some(favorite) = favorite {
                let paths = config.favorites.entry(serial.into()).or_default();
                paths.retain(|p| p != &path);
                if favorite {
                    paths.push(path);
                }
                return Ok(());
            } else {
                config.recent_paths.entry(serial.into()).or_default()
            };
            paths.retain(|p| p != &path);
            paths.insert(0, path);
            paths.truncate(10);
            Ok(())
        })
    }

    pub fn export_config(&self, path: &str) -> Result<()> {
        let path = Path::new(path);
        if !path.is_absolute() || path == self.config_path {
            return Err("请选择不同的配置导出路径。".into());
        }
        let mut temporary = tempfile::NamedTempFile::new_in(path.parent().ok_or("导出路径无效")?)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&mut temporary, &self.configuration()?)
            .map_err(|e| e.to_string())?;
        temporary.as_file().sync_all().map_err(|e| e.to_string())?;
        temporary.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn import_config(&self, path: &str) -> Result<Bootstrap> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err("配置文件超过 8 MiB。".into());
        }
        let value: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("配置 JSON 无效：{e}"))?;
        let config = if value.get("common").is_some() || value.get("scrcpy").is_some() {
            import_legacy(&value, &self.settings()?)?
        } else {
            if value.get("saveDir").is_none() {
                return Err("无法识别此配置文件。".into());
            }
            serde_json::from_value(value).map_err(|e| e.to_string())?
        };
        validate_settings(&config.settings)?;
        for (serial, profile) in &config.profiles {
            validate_serial(serial)?;
            validate_profile(profile)?;
            let mut effective =
                serde_json::to_value(&config.settings).map_err(|e| e.to_string())?;
            merge_profile(&mut effective, profile);
            validate_settings(&serde_json::from_value(effective).map_err(|e| e.to_string())?)?;
        }
        for (key, profile) in &config.app_profiles {
            let (serial, app) = key.split_once('/').ok_or("应用配置标识无效")?;
            validate_serial(serial)?;
            devices::validate_app_key(app)?;
            validate_profile(profile)?;
            let mut effective =
                serde_json::to_value(&config.settings).map_err(|e| e.to_string())?;
            if let Some(device) = config.profiles.get(serial) {
                merge_profile(&mut effective, device);
            }
            merge_profile(&mut effective, profile);
            validate_settings(&serde_json::from_value(effective).map_err(|e| e.to_string())?)?;
        }
        for device in config.devices.values() {
            validate_serial(&device.serial)?;
        }
        for paths in config
            .favorites
            .values()
            .chain(config.recent_paths.values())
        {
            for path in paths {
                files::remote_path(path)?;
            }
        }
        self.update_config(|current| {
            *current = config;
            Ok(())
        })?;
        self.bootstrap()
    }
}

fn merge_profile(value: &mut Value, profile: &Profile) {
    for (key, item) in profile {
        if item.is_null() {
            continue;
        }
        if key == "scrcpyOptions" {
            if let (Some(base), Some(overrides)) = (value[key].as_object_mut(), item.as_object()) {
                base.extend(
                    overrides
                        .iter()
                        .filter(|(_, v)| !v.is_null())
                        .map(|(k, v)| (k.clone(), v.clone())),
                );
            }
        } else {
            value[key] = item.clone();
        }
    }
}

fn validate_profile(profile: &Profile) -> Result<()> {
    const KEYS: &[&str] = &[
        "saveDir",
        "maxSize",
        "maxFps",
        "bitrateMbps",
        "nativeMirror",
        "audio",
        "stayAwake",
        "showTouches",
        "scrcpyOptions",
        "extraArgs",
    ];
    if profile.keys().any(|key| !KEYS.contains(&key.as_str())) {
        return Err("设备配置包含不允许覆盖的全局字段。".into());
    }
    if profile
        .get("scrcpyOptions")
        .is_some_and(|v| !v.is_object() && !v.is_null())
    {
        return Err("scrcpyOptions 应为参数对象。".into());
    }
    Ok(())
}

pub(super) fn validate_options(settings: &Settings) -> Result<()> {
    if settings.concurrency > 16 {
        return Err("并发上限不能超过 16。".into());
    }
    for (key, value) in &settings.scrcpy_options {
        if !key.starts_with("--")
            || key.len() > 80
            || !key[2..]
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || [
                "--serial",
                "--select-usb",
                "--select-tcpip",
                "--tcpip",
                "--record",
                "--start-app",
                "--otg",
            ]
            .contains(&key.as_str())
        {
            return Err(format!("不允许的 scrcpy 参数：{key}"));
        }
        if value.is_array()
            || value.is_object()
            || value
                .as_str()
                .is_some_and(|v| v.contains('\0') || v.len() > 4096)
        {
            return Err(format!("参数值无效：{key}"));
        }
    }
    if settings.extra_args.len() > 100
        || settings.extra_args.iter().any(|arg| {
            arg.contains('\0')
                || arg.len() > 4096
                || !arg.starts_with("--")
                || [
                    "--serial",
                    "--select-usb",
                    "--select-tcpip",
                    "--tcpip",
                    "--start-app",
                    "--record",
                    "--otg",
                ]
                .iter()
                .any(|key| arg == key || arg.starts_with(&format!("{key}=")))
        })
    {
        return Err("追加参数应逐项填写完整的 --参数 或 --参数=值，设备和应用由界面选择。".into());
    }
    for (key, value) in &settings.environment {
        if key.is_empty()
            || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || value.contains('\0')
        {
            return Err("环境变量名称或值无效。".into());
        }
    }
    Ok(())
}

fn legacy_arguments(text: &str) -> Result<Vec<String>> {
    let words = shell_words::split(text).map_err(|e| e.to_string())?;
    let mut args = Vec::new();
    let mut words = words.into_iter().peekable();
    while let Some(mut word) = words.next() {
        if word.starts_with("--")
            && !word.contains('=')
            && words.peek().is_some_and(|next| !next.starts_with("--"))
        {
            word.push('=');
            word.push_str(&words.next().unwrap());
        }
        args.push(word);
    }
    Ok(args)
}

fn legacy_profile(value: &Value) -> Result<Profile> {
    let mut profile = Profile::new();
    if let Some(object) = value.as_object() {
        let mut options = Map::new();
        for (key, value) in object {
            if value.is_null() || value.as_str() == Some("") {
                continue;
            }
            let mapped = match key.as_str() {
                "--max-size" => Some("maxSize"),
                "--max-fps" => Some("maxFps"),
                "--stay-awake" => Some("stayAwake"),
                "--show-touches" => Some("showTouches"),
                "saveDir" => Some("saveDir"),
                _ => None,
            };
            if let Some(mapped) = mapped {
                profile.insert(mapped.into(), value.clone());
            } else if key == "--no-audio" {
                profile.insert(
                    "audio".into(),
                    Value::Bool(!value.as_bool().unwrap_or(false)),
                );
            } else if key == "--video-bit-rate" {
                if let Some(text) = value.as_str() {
                    if let Ok(rate) = text.trim_end_matches(['M', 'm']).parse::<u16>() {
                        profile.insert("bitrateMbps".into(), rate.into());
                    }
                }
            } else if key == "scrcpyAppend" {
                if let Some(text) = value.as_str() {
                    profile.insert(
                        "extraArgs".into(),
                        serde_json::json!(legacy_arguments(text)?),
                    );
                }
            } else if key.starts_with("--") && key != "--keyboard-inject" {
                options.insert(key.clone(), value.clone());
            }
        }
        profile.insert("scrcpyOptions".into(), Value::Object(options));
    }
    Ok(profile)
}

fn import_legacy(value: &Value, defaults: &Settings) -> Result<Configuration> {
    let mut settings = serde_json::to_value(defaults).map_err(|e| e.to_string())?;
    merge_profile(&mut settings, &legacy_profile(&value["scrcpy"]["global"])?);
    if let Some(common) = value["common"].as_object() {
        for key in ["saveDir", "autoConnect", "autoMirror", "floatControl"] {
            if let Some(value) = common.get(key) {
                settings[key] = value.clone();
            }
        }
        if let Some(limit) = common.get("concurrencyLimit") {
            settings["concurrency"] = limit.clone();
        }
        for (legacy, current, tool) in [
            ("adbDir", "adbPath", "adb"),
            ("scrcpyDir", "scrcpyPath", "scrcpy"),
        ] {
            if let Some(path) = common
                .get(legacy)
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty())
            {
                let mut path = PathBuf::from(path);
                if path.is_dir() {
                    path = path.join(format!("{tool}{}", env::consts::EXE_SUFFIX));
                }
                settings[current] = display_path(path).into();
            }
        }
        if let Some(append) = common.get("scrcpyAppend").and_then(Value::as_str) {
            settings["extraArgs"] = serde_json::json!(legacy_arguments(append)?);
        }
    }
    let mut config = Configuration {
        settings: serde_json::from_value(settings).map_err(|e| e.to_string())?,
        ..Configuration::default()
    };
    if let Some(scopes) = value["scrcpy"].as_object() {
        for (serial, scope) in scopes {
            if serial != "global" && scope.is_object() {
                config
                    .profiles
                    .insert(serial.clone(), legacy_profile(scope)?);
            }
        }
    }
    if let Some(devices) = value["launch"].as_object() {
        for (serial, apps) in devices {
            if let Some(apps) = apps.as_object() {
                for (key, value) in apps {
                    let (user, package) = key.split_once('_').ok_or("旧版应用配置标识无效")?;
                    let user: u32 = user.parse().map_err(|_| "旧版应用用户 ID 无效")?;
                    let mut profile = legacy_profile(&value["scrcpy"])?;
                    if let Some(landscape) = value["landscape"].as_bool() {
                        let options = profile
                            .entry("scrcpyOptions")
                            .or_insert_with(|| serde_json::json!({}))
                            .as_object_mut()
                            .ok_or("应用配置无效")?;
                        if !options.contains_key("--new-display") {
                            options.insert(
                                "--new-display".into(),
                                if landscape { "1920x1080" } else { "1080x1920" }.into(),
                            );
                        }
                    }
                    config
                        .app_profiles
                        .insert(format!("{serial}/{package}@{user}"), profile);
                }
            }
        }
    }
    if let Some(devices) = value["device"].as_object() {
        for (id, item) in devices {
            config.devices.insert(
                id.clone(),
                Device {
                    serial: id.clone(),
                    status: "offline".into(),
                    model: item["name"].as_str().unwrap_or(id).into(),
                    remark: item["remark"].as_str().unwrap_or("").into(),
                    physical_serial: item["serialNo"].as_str().unwrap_or("").into(),
                    connection: if id.contains(':') || id.starts_with("adb-") {
                        "wireless"
                    } else {
                        "usb"
                    }
                    .into(),
                },
            );
        }
    }
    Ok(config)
}
