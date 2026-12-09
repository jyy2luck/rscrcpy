<script setup>
import { computed, ref, watch } from "vue";
import { ElMessage } from "element-plus";
import { open, save } from "@tauri-apps/plugin-dialog";
import { call } from "../lib/api";
import { workspace, run, confirm, clone } from "../lib/workspace";
import { settingsGroups, profileFromForm } from "../lib/settings";
const activeGroup = ref("连接与控制");
const scope = ref("global"); const app = ref(""); const form = ref(null); const overrideKeys = ref([]); const extra = ref(""); const environment = ref(""); const saving = ref(false); const saveError = ref("");
const global = computed(() => scope.value === "global");
const appKeys = computed(() => [...new Set([...Object.keys(workspace.runtime?.config.appProfiles || {}).filter(k => k.startsWith(`${scope.value}/`)).map(k => k.slice(scope.value.length + 1)), ...(app.value ? [app.value] : [])])]);
const visibleSettings = computed(() => settingsGroups.map(group => ({
  ...group,
  fields: group.fields.filter(([key]) => key !== "nativeMirror" || (workspace.runtime?.nativeMirrorAvailable && !app.value)),
})));
const groups = computed(() => [...(global.value ? ["连接与控制"] : []), ...visibleSettings.value.map(g => g.title), "文件与工具", "高级参数"]);
watch(groups, list => { if (!list.includes(activeGroup.value)) activeGroup.value = list[0]; });
async function openScope(serial, packageKey = "") { scope.value = serial; await Promise.resolve(); app.value = packageKey; activeGroup.value = "画面"; }
defineExpose({ openScope });
let loadEpoch = 0;
let editEpoch = 0;
let loadingForm = false;
let applyingSave = false;
let saveQueue = Promise.resolve();
async function load(preserveInputs = false, pending = saveQueue) {
  const epoch = ++loadEpoch;
  if (!workspace.runtime) return;
  const serial = scope.value, packageKey = app.value;
  if (!preserveInputs) { loadingForm = true; form.value = null; loadingForm = false; saveError.value = ""; }
  await pending;
  if (epoch !== loadEpoch) return;
  const current = serial === "global" ? clone(workspace.runtime.settings) : await call("get_settings", { serial, app: packageKey || null });
  if (epoch !== loadEpoch) return;
  loadingForm = true;
  form.value = current; form.value.scrcpyOptions ||= {};
  const profile = packageKey ? workspace.runtime.config.appProfiles[`${serial}/${packageKey}`] : workspace.runtime.config.profiles[serial];
  overrideKeys.value = profile ? [...Object.keys(profile).filter(k => k !== "scrcpyOptions"), ...Object.keys(profile.scrcpyOptions || {})] : [];
  if (!preserveInputs || !enabled("extraArgs")) extra.value = current.extraArgs.join("\n");
  if (!preserveInputs) environment.value = JSON.stringify(current.environment || {}, null, 2);
  loadingForm = false;
}
watch(scope, () => { app.value = ""; }, { flush: "sync" });
watch([scope, app, () => workspace.runtime], () => { if (!applyingSave) run(() => load()); }, { immediate: true, flush: "sync" });
function enabled(key) { return global.value || overrideKeys.value.includes(key); }
function value(field) { return field[0].startsWith("--") ? form.value.scrcpyOptions : form.value; }
watch([form, overrideKeys, extra, environment], () => {
  if (loadingForm || !form.value) return;
  ++loadEpoch;
  const epoch = ++editEpoch;
  const serial = scope.value, packageKey = app.value || null;
  let command, args;
  try {
    const settings = clone(form.value);
    settings.extraArgs = extra.value.split("\n").map(s => s.trim()).filter(Boolean);
    if (serial === "global") {
      try { settings.environment = JSON.parse(environment.value); }
      catch { throw new Error("环境变量需填写有效的 JSON 对象。"); }
      if (!settings.environment || Array.isArray(settings.environment) || typeof settings.environment !== "object") throw new Error("环境变量需填写 JSON 对象。");
      command = "save_settings"; args = { settings };
    } else {
      command = "save_profile"; args = { serial, app: packageKey, profile: profileFromForm(settings, overrideKeys.value) };
    }
  } catch (error) { saveError.value = String(error.message || error); saving.value = false; return; }
  saving.value = true; saveError.value = "";
  // Serialize captured edits so a slow response cannot overwrite a newer scope or value.
  saveQueue = saveQueue.then(async () => {
    try {
      const runtime = await call(command, args);
      applyingSave = true;
      try { workspace.runtime = runtime; } finally { applyingSave = false; }
      if (epoch === editEpoch && serial === scope.value && packageKey === (app.value || null)) await load(true, Promise.resolve());
    } catch (error) {
      const message = String(error.message || error);
      if (epoch === editEpoch && serial === scope.value && packageKey === (app.value || null)) saveError.value = message;
      else ElMessage.error(`自动保存失败（${serial === "global" ? "全局配置" : `${serial}${packageKey ? ` / ${packageKey}` : ""}`}）：${message}`);
    } finally { if (epoch === editEpoch) saving.value = false; }
  });
}, { deep: true, flush: "sync" });
function reset() { run(async () => { await confirm(global.value ? "重置全局设置？设备记录和独立配置会保留。" : "清除当前独立配置，恢复继承上层设置？"); await saveQueue; workspace.runtime = await call("reset_profile", { serial: global.value ? null : scope.value, app: app.value || null }); }); }
function importConfig() { run(async () => { const path = await open({ filters: [{ name: "配置 JSON", extensions: ["json"] }] }); if (!path) return; await confirm("导入会替换 Rust 版当前配置和设备历史。支持原 Electron 配置；原始文件不会被修改。建议先导出备份。"); await saveQueue; workspace.runtime = await call("import_config", { path }); scope.value = "global"; ElMessage.success("配置导入成功"); }); }
function exportConfig() { run(async () => { const path = await save({ defaultPath: "rscrcpy-config.json", filters: [{ name: "JSON", extensions: ["json"] }] }); if (path) { await saveQueue; if (saveError.value) throw new Error(`当前配置尚未保存：${saveError.value}`); await call("export_config", { path }); ElMessage.success("配置已导出"); } }); }
function choose(field, directory) { run(async () => { const path = await open({ directory, multiple: false }); if (path) form.value[field] = path; }); }
</script>

<template>
  <div class="settings-page">
    <section class="settings-card"><div class="settings-scope"><el-select v-model="scope" aria-label="配置范围"><el-option label="全局配置" value="global"/><el-option v-for="d in workspace.devices" :key="d.serial" :value="d.serial" :label="`${d.remark || d.model} · ${d.serial}`"/></el-select><el-select v-if="!global" v-model="app" clearable placeholder="设备配置（可选择应用配置）" aria-label="应用配置范围"><el-option v-for="key in appKeys" :key="key" :value="key" :label="key"/></el-select><el-button @click="exportConfig" :disabled="!form">导出</el-button><el-button @click="importConfig" :disabled="!form">导入旧版／新版</el-button><el-button @click="reset" :disabled="!form">{{ global ? '重置全局' : '恢复继承' }}</el-button></div><p class="form-help">{{ global ? '全局设置供所有设备使用。' : '勾选「独立设置」的项目才会覆盖上层配置；未勾选的项目持续继承。' }}</p></section>
    <nav class="settings-groups" aria-label="设置分组"><button v-for="name in groups" :key="name" :class="{ selected: activeGroup === name }" :aria-pressed="activeGroup === name" @click="activeGroup = name">{{ name }}</button></nav>
    <el-empty v-if="!form" description="打开桌面应用后可编辑配置。"/>
    <template v-if="form">
      <section v-if="global" v-show="activeGroup === '连接与控制'" class="settings-card"><div class="section-heading"><h2>连接与控制</h2></div><div class="form-grid"><el-checkbox v-model="form.autoConnect">启动时重连历史无线设备</el-checkbox><el-checkbox v-model="form.autoMirror">设备连接后自动投屏</el-checkbox><el-checkbox v-model="form.floatControl">投屏／录屏时打开浮动控制栏</el-checkbox><el-form-item label="并发任务上限"><el-input-number v-model="form.concurrency" :min="1" :max="16"/></el-form-item></div></section>
      <section v-for="group in visibleSettings" :key="group.title" v-show="activeGroup === group.title" class="settings-card"><div class="section-heading"><h2>{{ group.title }}</h2></div><el-form label-position="top"><div class="form-grid"><el-form-item v-for="field in group.fields" :key="field[0]"><template #label><span>{{ field[1] }}</span><el-checkbox v-if="!global" v-model="overrideKeys" :value="field[0]" size="small" class="override-check">独立设置</el-checkbox></template><el-switch v-if="field[2] === 'switch'" v-model="value(field)[field[0]]" :disabled="!enabled(field[0])" :aria-label="field[1]"/><el-input-number v-else-if="field[2] === 'number'" v-model="value(field)[field[0]]" :min="field[3]" :max="field[4]" :disabled="!enabled(field[0])" :aria-label="field[1]"/><el-select v-else-if="field[2] === 'select'" v-model="value(field)[field[0]]" clearable :disabled="!enabled(field[0])" placeholder="使用默认值" :aria-label="field[1]"><el-option v-for="option in field[3]" :key="option" :value="option" :label="option"/></el-select><el-input v-else v-model="value(field)[field[0]]" clearable :disabled="!enabled(field[0])" :aria-label="field[1]" placeholder="使用默认值"/></el-form-item></div></el-form></section>
      <section v-show="activeGroup === '文件与工具'" class="settings-card"><div class="section-heading"><h2>文件与工具</h2></div><el-form label-position="top"><el-form-item label="文件保存目录"><template v-if="!global" #label>文件保存目录 <el-checkbox v-model="overrideKeys" value="saveDir">独立设置</el-checkbox></template><div class="path-field"><el-input v-model="form.saveDir" :disabled="!enabled('saveDir')"/><el-button :disabled="!enabled('saveDir')" @click="choose('saveDir', true)">选择目录</el-button></div></el-form-item><template v-if="global"><el-form-item v-for="[field,label] in [['adbPath','ADB 可执行文件'],['scrcpyPath','scrcpy 可执行文件']]" :key="field" :label="label"><div class="path-field"><el-input v-model="form[field]" clearable placeholder="留空使用自带工具"/><el-button @click="choose(field, false)">选择文件</el-button></div></el-form-item></template></el-form></section>
      <section v-show="activeGroup === '高级参数'" class="settings-card"><div class="section-heading"><h2>高级参数</h2><p>每行一个完整参数，例如 --video-codec=h265。值中有空格时直接填写，无需 shell 引号。</p></div><el-checkbox v-if="!global" v-model="overrideKeys" value="extraArgs">独立设置追加参数</el-checkbox><el-input v-model="extra" type="textarea" :rows="4" :disabled="!enabled('extraArgs')" aria-label="追加 scrcpy 参数"/><template v-if="global"><p>工具环境变量（JSON 对象）</p><el-input v-model="environment" type="textarea" :rows="3" aria-label="工具环境变量"/></template></section>
      <div class="settings-status"><span role="status" aria-live="polite" :class="{ 'error-text': saveError }">{{ saveError ? `自动保存失败：${saveError}` : saving ? '正在自动保存…' : '修改后自动保存，投屏参数在下次启动会话时应用。' }}</span><span class="form-help config-path">配置文件：{{ workspace.runtime.configPath }}</span></div>
    </template>
  </div>
</template>
