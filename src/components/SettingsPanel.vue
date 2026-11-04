<script setup>
import { computed, ref, watch } from "vue";
import { ElMessage } from "element-plus";
import { open, save } from "@tauri-apps/plugin-dialog";
import { call } from "../lib/api";
import { workspace, run, confirm, reload, clone } from "../lib/workspace";
import { settingsGroups, profileFromForm } from "../lib/settings";
const scope = ref("global"); const app = ref(""); const form = ref(null); const overrideKeys = ref([]); const extra = ref(""); const environment = ref(""); const saving = ref(false);
const global = computed(() => scope.value === "global");
const appKeys = computed(() => Object.keys(workspace.runtime?.config.appProfiles || {}).filter(k => k.startsWith(`${scope.value}/`)).map(k => k.slice(scope.value.length + 1)));
let loadEpoch = 0;
async function load() {
  if (!workspace.runtime) return;
  const epoch = ++loadEpoch;
  const current = global.value ? clone(workspace.runtime.settings) : await call("get_settings", { serial: scope.value, app: app.value || null });
  if (epoch !== loadEpoch) return;
  form.value = current; form.value.scrcpyOptions ||= {};
  const profile = app.value ? workspace.runtime.config.appProfiles[`${scope.value}/${app.value}`] : workspace.runtime.config.profiles[scope.value];
  overrideKeys.value = profile ? [...Object.keys(profile).filter(k => k !== "scrcpyOptions"), ...Object.keys(profile.scrcpyOptions || {})] : [];
  extra.value = current.extraArgs.join("\n"); environment.value = JSON.stringify(current.environment || {}, null, 2);
}
watch(scope, () => { app.value = ""; });
watch([scope, app, () => workspace.runtime], () => run(load), { immediate: true });
function enabled(key) { return global.value || overrideKeys.value.includes(key); }
function value(field) { return field[0].startsWith("--") ? form.value.scrcpyOptions : form.value; }
async function saveForm() {
  saving.value = true;
  await run(async () => {
    const settings = clone(form.value);
    settings.extraArgs = extra.value.split("\n").map(s => s.trim()).filter(Boolean);
    if (global.value) { settings.environment = JSON.parse(environment.value); workspace.runtime = await call("save_settings", { settings }); }
    else workspace.runtime = await call("save_profile", { serial: scope.value, app: app.value || null, profile: profileFromForm(settings, overrideKeys.value) });
    ElMessage.success("配置已保存，下次启动投屏、录屏或应用时生效。");
  });
  saving.value = false;
}
function reset() { run(async () => { await confirm(global.value ? "重置全局设置？设备记录和独立配置会保留。" : "清除当前独立配置，恢复继承上层设置？"); workspace.runtime = await call("reset_profile", { serial: global.value ? null : scope.value, app: app.value || null }); }); }
function importConfig() { run(async () => { const path = await open({ filters: [{ name: "配置 JSON", extensions: ["json"] }] }); if (!path) return; await confirm("导入会替换 Rust 版当前配置和设备历史。支持原 Electron 配置；原始文件不会被修改。建议先导出备份。"); workspace.runtime = await call("import_config", { path }); scope.value = "global"; ElMessage.success("配置导入成功"); }); }
function exportConfig() { run(async () => { const path = await save({ defaultPath: "rscrcpy-config.json", filters: [{ name: "JSON", extensions: ["json"] }] }); if (path) { await call("export_config", { path }); ElMessage.success("配置已导出"); } }); }
function choose(field, directory) { run(async () => { const path = await open({ directory, multiple: false }); if (path) form.value[field] = path; }); }
</script>

<template>
  <div class="settings-page">
    <section class="settings-card"><div class="settings-scope"><el-select v-model="scope" aria-label="配置范围"><el-option label="全局配置" value="global"/><el-option v-for="d in workspace.devices" :key="d.serial" :value="d.serial" :label="`${d.remark || d.model} · ${d.serial}`"/></el-select><el-select v-if="!global" v-model="app" clearable placeholder="设备配置（可选择应用配置）" aria-label="应用配置范围"><el-option v-for="key in appKeys" :key="key" :value="key" :label="key"/></el-select><el-button @click="exportConfig" :disabled="!form">导出</el-button><el-button @click="importConfig" :disabled="!form">导入旧版／新版</el-button><el-button @click="reset" :disabled="!form">{{ global ? '重置全局' : '恢复继承' }}</el-button></div><p class="form-help">{{ global ? '全局设置供所有设备使用。' : '勾选「独立设置」的项目才会覆盖上层配置；未勾选的项目持续继承。' }}</p></section>
    <template v-if="form">
      <section v-if="global" class="settings-card"><div class="section-heading"><h2>连接与控制</h2></div><div class="form-grid"><el-checkbox v-model="form.autoConnect">启动时重连历史无线设备</el-checkbox><el-checkbox v-model="form.autoMirror">设备连接后自动投屏</el-checkbox><el-checkbox v-model="form.floatControl">投屏／录屏时打开浮动控制栏</el-checkbox><el-form-item label="并发任务上限"><el-input-number v-model="form.concurrency" :min="1" :max="16"/></el-form-item></div></section>
      <section v-for="group in settingsGroups" :key="group.title" class="settings-card"><div class="section-heading"><h2>{{ group.title }}</h2></div><el-form label-position="top"><div class="form-grid"><el-form-item v-for="field in group.fields" :key="field[0]"><template #label><span>{{ field[1] }}</span><el-checkbox v-if="!global" v-model="overrideKeys" :value="field[0]" size="small" class="override-check">独立设置</el-checkbox></template><el-switch v-if="field[2] === 'switch'" v-model="value(field)[field[0]]" :disabled="!enabled(field[0])" :aria-label="field[1]"/><el-input-number v-else-if="field[2] === 'number'" v-model="value(field)[field[0]]" :min="field[3]" :max="field[4]" :disabled="!enabled(field[0])" :aria-label="field[1]"/><el-select v-else-if="field[2] === 'select'" v-model="value(field)[field[0]]" clearable :disabled="!enabled(field[0])" placeholder="使用默认值" :aria-label="field[1]"><el-option v-for="option in field[3]" :key="option" :value="option" :label="option"/></el-select><el-input v-else v-model="value(field)[field[0]]" clearable :disabled="!enabled(field[0])" :aria-label="field[1]" placeholder="使用默认值"/></el-form-item></div></el-form></section>
      <section class="settings-card"><div class="section-heading"><h2>文件与工具</h2></div><el-form label-position="top"><el-form-item label="文件保存目录"><template v-if="!global" #label>文件保存目录 <el-checkbox v-model="overrideKeys" value="saveDir">独立设置</el-checkbox></template><div class="path-field"><el-input v-model="form.saveDir" :disabled="!enabled('saveDir')"/><el-button :disabled="!enabled('saveDir')" @click="choose('saveDir', true)">选择目录</el-button></div></el-form-item><template v-if="global"><el-form-item v-for="[field,label] in [['adbPath','ADB 可执行文件'],['scrcpyPath','scrcpy 可执行文件']]" :key="field" :label="label"><div class="path-field"><el-input v-model="form[field]" clearable placeholder="留空使用自带工具"/><el-button @click="choose(field, false)">选择文件</el-button></div></el-form-item></template></el-form></section>
      <section class="settings-card"><div class="section-heading"><h2>高级参数</h2><p>每行一个完整参数，例如 --video-codec=h265。值中有空格时直接填写，无需 shell 引号。</p></div><el-checkbox v-if="!global" v-model="overrideKeys" value="extraArgs">独立设置追加参数</el-checkbox><el-input v-model="extra" type="textarea" :rows="4" :disabled="!enabled('extraArgs')" aria-label="追加 scrcpy 参数"/><template v-if="global"><p>工具环境变量（JSON 对象）</p><el-input v-model="environment" type="textarea" :rows="3" aria-label="工具环境变量"/></template></section>
      <div class="settings-save"><el-button type="primary" :loading="saving" @click="saveForm">保存当前配置</el-button><span class="form-help">{{ workspace.runtime.configPath }}</span></div>
    </template>
  </div>
</template>
