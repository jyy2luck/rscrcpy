export const settingsGroups = [
  { title: "录屏", fields: [
    ["--record-format", "视频格式", "select", ["mp4", "mkv"]],
    ["--record-orientation", "录制方向", "select", ["0", "90", "180", "270"]],
    ["--time-limit", "最长时长（秒，0 为不限）", "number", 0, 86400],
    ["--no-video-playback", "录制时不显示投屏画面", "switch"],
    ["--no-audio-playback", "录制时不播放声音", "switch"],
  ]},
  { title: "画面", fields: [
    ["nativeMirror", "Rust 投屏（USB 画面与点击）", "switch"],
    ["maxSize", "最大尺寸", "number", 0, 8192], ["maxFps", "帧率上限", "number", 0, 240], ["bitrateMbps", "视频码率 (Mbps)", "number", 1, 100],
    ["--video-codec", "视频编码", "select", ["h264", "h265", "av1"]], ["--video-encoder", "视频编码器", "text"],
    ["--display-id", "设备显示器 ID", "text"], ["--display-orientation", "显示方向", "select", ["0", "90", "180", "270", "flip0", "flip90", "flip180", "flip270"]],
    ["--crop", "裁剪（宽:高:X:Y）", "text"], ["--angle", "旋转角度", "text"], ["--video-buffer", "视频缓冲 (ms)", "text"],
  ]},
  { title: "音频", fields: [
    ["audio", "转发设备音频", "switch"], ["--audio-dup", "保留设备声音", "switch"],
    ["--audio-source", "音频源", "select", ["output", "playback", "mic", "mic-unprocessed", "mic-camcorder", "mic-voice-recognition", "mic-voice-communication", "voice-call", "voice-call-uplink", "voice-call-downlink"]],
    ["--audio-codec", "音频编码", "select", ["opus", "aac", "flac", "raw"]], ["--audio-bit-rate", "音频码率（如 128K）", "text"],
    ["--audio-buffer", "音频缓冲 (ms)", "text"], ["--audio-output-buffer", "音频输出缓冲 (ms)", "text"],
  ]},
  { title: "设备", fields: [
    ["stayAwake", "充电时保持唤醒", "switch"], ["showTouches", "展示触摸点", "switch"], ["--keep-active", "保持活跃", "switch"],
    ["--turn-screen-off", "投屏时关闭手机屏幕", "switch"], ["--power-off-on-close", "投屏结束后熄屏", "switch"],
    ["--no-power-on", "投屏时不自动亮屏", "switch"], ["--screen-off-timeout", "屏幕超时（秒）", "text"],
  ]},
  { title: "输入", fields: [
    ["--mouse", "鼠标模式", "select", ["sdk", "uhid", "aoa", "disabled"]], ["--mouse-bind", "鼠标绑定", "text"],
    ["--keyboard", "键盘模式", "select", ["sdk", "uhid", "aoa", "disabled"]],
    ["--prefer-text", "优先文本注入", "switch"], ["--raw-key-events", "原始按键事件", "switch"],
    ["--gamepad", "游戏手柄", "select", ["uhid", "aoa", "disabled"]], ["--no-clipboard-autosync", "关闭剪贴板自动同步", "switch"],
  ]},
  { title: "投屏窗口", fields: [
    ["--window-width", "宽度", "text"], ["--window-height", "高度", "text"], ["--window-x", "横坐标", "text"], ["--window-y", "纵坐标", "text"],
    ["--always-on-top", "始终置顶", "switch"], ["--window-borderless", "无边框", "switch"], ["--fullscreen", "全屏", "switch"],
    ["--disable-screensaver", "禁用屏幕保护", "switch"], ["--background-color", "背景色（如 000000）", "text"],
  ]},
  { title: "应用独立显示器", fields: [
    ["--new-display", "分辨率／DPI（如 1920x1080/160）", "text"], ["--display-ime-policy", "输入法显示策略", "select", ["local", "fallback", "hide"]],
    ["--no-vd-destroy-content", "关闭时保留应用内容", "switch"],
  ]},
];

export function profileFromForm(form, keys) {
  const profile = { scrcpyOptions: {} };
  for (const key of keys) {
    if (key.startsWith("--")) profile.scrcpyOptions[key] = form.scrcpyOptions[key] ?? false;
    else profile[key] = structuredClone(form[key]);
  }
  return profile;
}
