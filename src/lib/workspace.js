import { h, reactive } from "vue";
import { Channel } from "@tauri-apps/api/core";
import { emit, emitTo } from "@tauri-apps/api/event";
import { call, isTauri } from "./api";
import { ElMessage, ElMessageBox } from "element-plus";

export const workspace = reactive({ runtime: null, devices: [], sessions: [], recordings: [], recordingBusy: {}, tasks: [], tab: "devices", serial: "", ready: false, error: "" });
export const controlSerial = new URLSearchParams(location.search).get("control");
export const clone = (value) => JSON.parse(JSON.stringify(value));

export async function run(action) {
  try { return await action(); }
  catch (error) { if (error !== "cancel" && error !== "close") ElMessage.error({ message: String(error?.message || error), duration: 6000 }); }
}

export async function confirm(message, title = "确认操作") {
  await ElMessageBox.confirm(message, title, { type: "warning", confirmButtonText: "确认", cancelButtonText: "取消" });
}

export function openTool(tab, serial = workspace.serial) {
  if (controlSerial) return run(async () => { await emitTo("main", "open-tool", { tab, serial }); await call("focus_main"); });
  workspace.serial = serial;
  workspace.tab = tab;
}

let refreshing = false;
let previousOnline = new Set();
const reportedErrors = new Set();
const reportedRecordings = new Set();
export async function refresh() {
  if (refreshing || !isTauri()) return;
  refreshing = true;
  try {
    [workspace.devices, workspace.sessions, workspace.recordings] = await Promise.all([call("list_devices"), call("list_sessions"), call("list_recordings")]);
    workspace.error = "";
    if (!controlSerial) for (const session of workspace.sessions) {
      if (session.status === "error" && !reportedErrors.has(session.pid)) {
        reportedErrors.add(session.pid);
        ElMessage.error({ message: `投屏失败（${session.id || session.serial}）：${session.logs.slice(-5).join("\n")}`, duration: 10000 });
      }
    }
    if (!controlSerial) for (const recording of workspace.recordings) {
      if (["completed", "error"].includes(recording.status) && !reportedRecordings.has(recording.id)) {
        reportedRecordings.add(recording.id);
        if (recording.status === "completed") ElMessage.success({ message: h("button", { class: "recording-saved", onClick: () => run(() => call("open_recording", { id: recording.id, reveal: true })) }, `录屏已保存：${recording.path}（点击定位文件）`), duration: 8000, showClose: true });
        else ElMessage.error({ message: recording.error || "录屏失败，请在设备的「更多 → 投屏／录屏日志」查看原因。", duration: 10000 });
      }
    }
    const online = new Set(workspace.devices.filter(d => d.status === "device").map(d => d.serial));
    const newlyOnline = [...online].filter(serial => !previousOnline.has(serial));
    previousOnline = online;
    if (!controlSerial && workspace.runtime?.settings.autoMirror) {
      for (const serial of newlyOnline) {
        if (!workspace.sessions.some(s => s.serial === serial && ["starting", "running"].includes(s.status))) await run(() => startMirror(serial));
      }
    }
  } catch (error) { workspace.error = String(error); }
  finally { refreshing = false; }
}

export async function reload() {
  workspace.runtime = await call("bootstrap");
  workspace.ready = true;
}

export async function startMirror(serial) {
  await call("start_mirror", { serial });
  if (workspace.runtime.settings.floatControl) await call("open_control", { serial });
}

export const activeRecording = serial => workspace.recordings.find(r => r.serial === serial && ["starting", "recording", "stopping"].includes(r.status));

export function updateRecording(recording) {
  const index = workspace.recordings.findIndex(r => r.id === recording.id);
  if (index < 0) workspace.recordings.unshift(recording); else workspace.recordings[index] = recording;
}

export async function toggleRecording(serial) {
  if (workspace.recordingBusy[serial]) return;
  const recording = activeRecording(serial);
  if (recording?.status === "stopping") return;
  workspace.recordingBusy[serial] = true;
  try {
    let updated;
    if (recording) {
      await call("stop_recording", { id: recording.id });
      updated = { ...recording, status: "stopping" };
    } else {
      const settings = await call("get_settings", { serial, app: null });
      const options = settings.scrcpyOptions || {};
      updated = await call("start_recording", { request: {
        serial,
        format: options["--record-format"] || "mp4",
        audio: settings.audio,
        orientation: Number(options["--record-orientation"] || 0),
        timeLimit: Number(options["--time-limit"] || 0),
        videoPlayback: !options["--no-video-playback"],
        audioPlayback: !options["--no-audio-playback"],
      } });
    }
    updateRecording(updated);
    await emit("recording-update", updated);
    if (!recording && !controlSerial && workspace.runtime?.settings.floatControl) await call("open_control", { serial });
  } finally {
    delete workspace.recordingBusy[serial];
  }
}

export function updateTransfer(event) {
  const index = workspace.tasks.findIndex(t => t.id === event.id);
  if (index < 0) workspace.tasks.unshift(event); else workspace.tasks[index] = event;
  if (event.status === "error") ElMessage.error({ message: `${event.file || "任务"}：${event.error}`, duration: 8000 });
  if (event.status === "completed") { ElMessage.success("任务已完成"); window.dispatchEvent(new Event("transfer-completed")); }
}

export async function launchTransfer(request, waitForCompletion = false) {
  const output = new Channel();
  let finish;
  const completion = new Promise(resolve => { finish = resolve; });
  output.onmessage = (event) => {
    updateTransfer(event);
    if (controlSerial) run(() => emitTo("main", "transfer-update", event));
    if (["completed", "error", "cancelled"].includes(event.status)) finish(event);
  };
  const id = await call("start_transfer", { request, output });
  if (waitForCompletion) {
    const event = await completion;
    if (event.status !== "completed") throw new Error(event.error || "任务已取消");
  }
  return id;
}

export async function batch(items, action) {
  const results = [];
  const concurrency = Math.max(1, workspace.runtime?.settings.concurrency || 5);
  let index = 0;
  await Promise.all(Array.from({ length: Math.min(items.length, concurrency) }, async () => {
    while (index < items.length) {
      const item = items[index++];
      try { await action(item); results.push({ item, success: true }); }
      catch (error) { results.push({ item, success: false, error: String(error) }); }
    }
  }));
  const failures = results.filter(r => !r.success);
  if (failures.length) ElMessage.error({ message: `${results.length - failures.length}/${results.length} 项成功\n${failures.map(r => `${r.item.serial || r.item}: ${r.error}`).join("\n")}`, duration: 10000 });
  else if (results.length) ElMessage.success(`已完成 ${results.length} 项操作`);
  return results;
}

export function splitEndpoint(serial) {
  const match = serial.match(/^(?:\[([^\]]+)\]|([^:]+)):(\d+)$/);
  if (!match) return null;
  return { host: match[1] || match[2], port: Number(match[3]) };
}
