import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createContext, SourceTextModule, SyntheticModule } from "node:vm";

const source = await readFile(new URL("../src/lib/workspace.js", import.meta.url), "utf8");
async function load({ settings = { audio: true }, control = false, invoke } = {}) {
  const calls = [], events = [], messages = [];
  const recording = { id: "recording-1", serial: "phone", status: "starting", logs: [] };
  const context = createContext({ URLSearchParams, location: { search: control ? "?control=phone" : "" } });
  const mocks = {
    vue: { reactive: value => value, h: (tag, props, text) => ({ tag, props, text }) },
    "@tauri-apps/api/core": { Channel: class {} },
    "@tauri-apps/api/event": { emit: async (...args) => events.push(args), emitTo: async (...args) => events.push(args) },
    "./api": {
      isTauri: () => true,
      call: async (command, args) => {
        calls.push({ command, args });
        if (invoke) await invoke(command, args);
        return { get_settings: settings, start_recording: recording, list_devices: [], list_sessions: [], list_recordings: state.workspace.recordings }[command];
      },
    },
    "element-plus": { ElMessage: { success: value => messages.push(value), error: value => messages.push(value) }, ElMessageBox: {} },
  };
  const module = new SourceTextModule(source, { context });
  await module.link(specifier => {
    const exports = mocks[specifier];
    assert(exports, `Unexpected import: ${specifier}`);
    return new SyntheticModule(Object.keys(exports), function () {
      for (const [name, value] of Object.entries(exports)) this.setExport(name, value);
    }, { context });
  });
  await module.evaluate();
  const state = module.namespace;
  state.workspace.runtime = { settings: { floatControl: true } };
  return { ...state, calls, events, messages };
}

// Effective device preferences drive one click; no modal, navigation, or main-window focus.
for (const control of [false, true]) {
  const state = await load({ control, settings: { audio: false, scrcpyOptions: {
    "--record-format": "mkv", "--record-orientation": "90", "--time-limit": 12,
    "--no-video-playback": true, "--no-audio-playback": true,
  } } });
  state.workspace.tab = "files";
  await state.toggleRecording("phone");
  assert.deepEqual(JSON.parse(JSON.stringify(state.calls[1])), { command: "start_recording", args: { request: {
    serial: "phone", format: "mkv", audio: false, orientation: 90, timeLimit: 12, videoPlayback: false, audioPlayback: false,
  } } });
  assert.equal(state.workspace.tab, "files");
  assert.equal(state.workspace.recordingDialog, undefined);
  assert.equal(state.activeRecording("phone").id, "recording-1");
  assert.deepEqual(state.calls.map(c => c.command), ["get_settings", "start_recording", ...(control ? [] : ["open_control"])]);
  assert.equal(state.events[0][0], "recording-update");

  await state.toggleRecording("phone");
  assert.equal(state.activeRecording("phone").status, "stopping");
  assert.equal(state.calls.at(-1).command, "stop_recording");
  const count = state.calls.length;
  await state.toggleRecording("phone");
  assert.equal(state.calls.length, count);
}

// Rapid clicks share a guard; failed starts can be retried, using defaults.
let release;
let fail = true;
const gate = new Promise(resolve => { release = resolve; });
const state = await load({ invoke: async command => {
  if (command === "get_settings" && fail) { await gate; throw new Error("offline"); }
} });
const pending = state.toggleRecording("phone");
await state.toggleRecording("phone");
assert.equal(state.calls.length, 1);
release();
await assert.rejects(pending, /offline/);
assert.equal(state.workspace.recordingBusy.phone, undefined);
fail = false;
await state.toggleRecording("phone");
const request = state.calls.find(c => c.command === "start_recording").args.request;
assert.equal(request.format, "mp4");
assert.equal(request.audio, true);
assert.equal(request.videoPlayback, true);
assert.equal(request.orientation, 0);
assert.equal(request.timeLimit, 0);

// Remote status replaces local state; completion is reported once with a working file link.
state.updateRecording({ id: "recording-1", serial: "phone", status: "completed", path: "/video.mp4", logs: [] });
await state.refresh();
await state.refresh();
assert.equal(state.activeRecording("phone"), undefined);
assert.equal(state.messages.length, 1);
await state.messages[0].message.props.onClick();
assert.equal(state.calls.at(-1).command, "open_recording");
assert.equal(state.calls.at(-1).args.reveal, true);
console.log("录屏交互检查通过：偏好继承、双入口直录、重复点击、失败重试、停止保存、完成提示。");
