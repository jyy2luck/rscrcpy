import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createContext, SourceTextModule, SyntheticModule } from "node:vm";
import * as vue from "vue";
import { settingsGroups, profileFromForm } from "../src/lib/settings.js";

const component = await readFile(new URL("../src/components/SettingsPanel.vue", import.meta.url), "utf8");
const source = component.match(/<script setup>([\s\S]*?)<\/script>/)[1];
const clone = value => JSON.parse(JSON.stringify(value));
const deferred = () => { let resolve; const promise = new Promise(done => { resolve = done; }); return { promise, resolve }; };

async function load(invoke = async () => {}) {
  const settings = { maxSize: 1920, maxFps: 60, audio: true, extraArgs: [], environment: {}, scrcpyOptions: {} };
  const stored = { settings, profiles: {}, appProfiles: {} };
  const bootstrap = () => clone({ settings: stored.settings, config: stored, configPath: "AppData/app.rscrcpy.desktop/settings.json" });
  const workspace = vue.reactive({ runtime: bootstrap(), devices: [] });
  const calls = [], errors = [], stops = [];
  const merge = (base, profile = {}) => ({ ...base, ...profile, scrcpyOptions: { ...base.scrcpyOptions, ...profile.scrcpyOptions } });
  const call = async (command, args) => {
    calls.push({ command, args: clone(args) });
    await invoke(command, args);
    if (command === "save_settings") stored.settings = clone(args.settings);
    if (command === "save_profile") (args.app ? stored.appProfiles : stored.profiles)[args.app ? `${args.serial}/${args.app}` : args.serial] = clone(args.profile);
    if (command === "get_settings") {
      const device = merge(stored.settings, stored.profiles[args.serial]);
      return clone(args.app ? merge(device, stored.appProfiles[`${args.serial}/${args.app}`]) : device);
    }
    return bootstrap();
  };
  const mocks = {
    vue: { ...vue, watch: (...args) => { const stop = vue.watch(...args); stops.push(stop); return stop; } },
    "element-plus": { ElMessage: { success() {}, error: message => errors.push(message) } },
    "@tauri-apps/plugin-dialog": { open: async () => "config.json", save: async () => "config.json" },
    "../lib/api": { call },
    "../lib/workspace": { workspace, clone, confirm: async () => {}, run: async action => { try { return await action(); } catch (error) { errors.push(error); } } },
    "../lib/settings": { settingsGroups, profileFromForm },
  };
  const context = createContext({ defineExpose() {}, structuredClone });
  const module = new SourceTextModule(`${source}\nexport { form, scope, app, overrideKeys, extra, environment, saving, saveError, openScope, exportConfig }; export const flushSaves = () => saveQueue;`, { context });
  await module.link(specifier => {
    const exports = mocks[specifier];
    assert(exports, `Unexpected import: ${specifier}`);
    return new SyntheticModule(Object.keys(exports), function () {
      for (const [key, value] of Object.entries(exports)) this.setExport(key, value);
    }, { context });
  });
  await module.evaluate();
  const state = module.namespace;
  const flush = async () => { for (let n = 0; n < 4; n++) { await vue.nextTick(); await state.flushSaves(); } };
  await flush();
  return { ...state, workspace, calls, stored, errors, flush, dispose: () => stops.forEach(stop => stop()) };
}

// Loading never writes. Global edits persist and update the runtime without a save button.
const state = await load();
assert.equal(state.calls.length, 0);
state.form.value.audio = false;
await state.flush();
assert.equal(state.stored.settings.audio, false);
assert.equal(state.workspace.runtime.settings.audio, false);
assert.equal(state.calls.filter(c => c.command === "save_settings").length, 1);

// Saving preserves unfinished lines and JSON formatting, and invalid JSON stays local.
state.extra.value = "--video-codec=h265\n";
await state.flush();
assert.equal(state.extra.value, "--video-codec=h265\n");
assert.deepEqual(state.stored.settings.extraArgs, ["--video-codec=h265"]);
const count = state.calls.length;
state.environment.value = "{";
await state.flush();
assert.equal(state.calls.length, count);
assert.match(state.saveError.value, /JSON/);
state.environment.value = "[]";
await state.flush();
assert.equal(state.calls.length, count);
state.environment.value = '{\n  "ADB_TRACE": "all"\n}';
await state.flush();
assert.deepEqual(state.stored.settings.environment, { ADB_TRACE: "all" });
assert.equal(state.saveError.value, "");
assert.equal(state.environment.value, '{\n  "ADB_TRACE": "all"\n}');

// Device/application overrides save independently; unchecking restores inherited values.
await state.openScope("phone"); await state.flush();
assert.equal(state.calls.at(-1).command, "get_settings");
state.overrideKeys.value = ["maxSize"];
state.form.value.maxSize = 1280;
await state.flush();
assert.equal(state.stored.profiles.phone.maxSize, 1280);
assert.equal(state.stored.settings.maxSize, 1920);
state.overrideKeys.value = [];
await state.flush();
assert.equal(state.form.value.maxSize, 1920);
assert.equal(state.stored.profiles.phone.maxSize, undefined);
await state.openScope("phone", "com.example.app"); await state.flush();
state.overrideKeys.value = ["--video-codec"];
state.form.value.scrcpyOptions["--video-codec"] = "h265";
await state.flush();
assert.equal(state.stored.appProfiles["phone/com.example.app"].scrcpyOptions["--video-codec"], "h265");
assert.deepEqual(state.stored.profiles.phone.scrcpyOptions, {});
assert.equal(state.errors.length, 0);
state.dispose();

// Slow responses must neither clobber typing nor write the edit into a newly selected scope.
const first = deferred(), second = deferred();
let saves = 0;
const delayed = await load(async command => {
  if (command === "save_settings") await (++saves === 1 ? first.promise : second.promise);
});
delayed.form.value.maxSize = 1000;
await vue.nextTick();
delayed.form.value.maxSize = 1400;
first.resolve();
for (let n = 0; n < 5; n++) await vue.nextTick();
assert.equal(delayed.form.value.maxSize, 1400);
delayed.scope.value = "another-phone";
second.resolve(); await delayed.flush();
assert.equal(delayed.stored.settings.maxSize, 1400);
assert.equal(delayed.form.value.maxSize, 1400);
assert.equal(delayed.calls.filter(c => c.command === "save_profile").length, 0);
assert.equal(delayed.saving.value, false);
delayed.dispose();

// A failed write to a previous scope still reports its origin after switching away.
const pendingFailure = deferred();
const switched = await load(async command => { if (command === "save_settings") { await pendingFailure.promise; throw new Error("disk unavailable"); } });
switched.form.value.audio = false;
await vue.nextTick();
switched.scope.value = "another-phone";
pendingFailure.resolve(); await switched.flush();
assert.equal(switched.errors.length, 1);
assert.match(switched.errors[0], /全局配置.*disk unavailable/);
assert.equal(switched.saveError.value, "");
switched.dispose();

// Write errors remain visible, and a later edit retries the complete current settings.
let fail = true;
const retry = await load(async command => { if (command === "save_settings" && fail) throw new Error("disk unavailable"); });
retry.form.value.maxSize = 1600;
await retry.flush();
assert.match(retry.saveError.value, /disk unavailable/);
assert.equal(retry.form.value.maxSize, 1600);
assert.equal(retry.stored.settings.maxSize, 1920);
retry.exportConfig(); await retry.flush();
assert.equal(retry.calls.some(c => c.command === "export_config"), false);
fail = false;
retry.form.value.audio = false;
await retry.flush();
assert.equal(retry.saveError.value, "");
assert.equal(retry.stored.settings.maxSize, 1600);
assert.equal(retry.stored.settings.audio, false);
retry.dispose();

assert(!component.includes("保存当前配置"));
const css = await readFile(new URL("../src/styles.css", import.meta.url), "utf8");
assert(!css.includes(".settings-save"));
console.log("设置自动保存检查通过：全局／设备／应用、继承恢复、连续修改、范围切换、JSON 校验与失败重试。");
