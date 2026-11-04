<script setup>
import { computed, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { call } from "../lib/api";
import { workspace, run, reload, refresh, clone, launchTransfer } from "../lib/workspace";
const emit = defineEmits(["configure"]);
const apps = ref([]); const loading = ref(false); const launching = ref(""); const search = ref(""); const orientations = ref({}); const configApp = ref(null); const appSettings = ref(""); let epoch = 0;
const filtered = computed(() => apps.value.filter(a => `${a.label} ${a.package} ${a.user}`.toLowerCase().includes(search.value.toLowerCase())));
const key = a => `${a.package}@${a.user}`;
async function load() {
  const serial = workspace.serial; const current = ++epoch; apps.value = [];
  if (!serial) return;
  loading.value = true;
  await run(async () => { const result = await call("list_apps", { serial }); if (current === epoch) { apps.value = result; orientations.value = Object.fromEntries(result.map(a => [key(a), workspace.runtime.config.appProfiles[`${serial}/${key(a)}`]?.scrcpyOptions?.["--new-display"]?.startsWith("1920x1080") || false])); } });
  if (current === epoch) loading.value = false;
}
watch(() => workspace.serial, load, { immediate: true });
function install() { run(async () => { const sources = await open({ multiple: true, filters: [{ name: "Android 安装包", extensions: ["apk"] }] }); if (sources?.length) await launchTransfer({ serial: workspace.serial, direction: "install", sources, destination: "", overwrite: false }); }); }
async function launch(app, newDisplay) {
  launching.value = key(app);
  await run(async () => {
    await call("launch_app", { request: { serial: workspace.serial, package: app.package, activity: app.activity, user: app.user, newDisplay, landscape: !!orientations.value[key(app)] } });
    if (newDisplay && workspace.runtime.settings.floatControl) await call("open_control", { serial: workspace.serial });
    await refresh();
  }); launching.value = "";
}
function setOrientation(app, enabled) { run(async () => { const profile = clone(workspace.runtime.config.appProfiles[`${workspace.serial}/${key(app)}`] || {}); profile.scrcpyOptions ||= {}; profile.scrcpyOptions["--new-display"] = enabled ? "1920x1080" : "1080x1920"; workspace.runtime = await call("save_profile", { serial: workspace.serial, app: key(app), profile }); }); }
function editConfig(app) { configApp.value = app; appSettings.value = JSON.stringify(workspace.runtime.config.appProfiles[`${workspace.serial}/${key(app)}`] || {}, null, 2); }
function saveConfig() { run(async () => { workspace.runtime = await call("save_profile", { serial: workspace.serial, app: key(configApp.value), profile: JSON.parse(appSettings.value) }); configApp.value = null; await load(); }); }
</script>
<template>
  <section class="device-panel apps-panel"><div class="tool-intro"><h2>设备应用</h2><p>在手机打开应用，或使用独立 scrcpy 窗口；应用设置优先于设备设置。</p></div><div class="panel-toolbar"><el-input v-model="search" clearable placeholder="搜索应用名称、包名或用户" aria-label="搜索应用"/><div class="toolbar-actions"><el-button :disabled="!workspace.serial" @click="install">安装 APK</el-button><el-button :loading="loading" :disabled="!workspace.serial" @click="load">刷新应用</el-button></div></div><el-table :data="filtered" v-loading="loading" :empty-text="workspace.serial ? '没有匹配的应用' : '请选择已连接设备'"><el-table-column prop="label" label="应用" min-width="160"/><el-table-column prop="package" label="包名" min-width="200" show-overflow-tooltip/><el-table-column prop="user" label="用户" width="70"/><el-table-column label="独立窗口方向" width="140"><template #default="{ row }"><el-switch :aria-label="`${row.label} 独立窗口横屏`" v-model="orientations[key(row)]" active-text="横屏" @change="setOrientation(row, $event)"/></template></el-table-column><el-table-column label="操作" min-width="330"><template #default="{ row }"><el-button size="small" :disabled="!!launching" @click="launch(row, false)">在手机打开</el-button><el-button type="primary" size="small" :loading="launching === key(row)" :disabled="!!launching" @click="launch(row, true)">独立窗口</el-button><el-button size="small" @click="emit('configure', workspace.serial, key(row))">设置</el-button><el-button size="small" text @click="editConfig(row)">JSON</el-button></template></el-table-column></el-table></section>
  <el-dialog :model-value="!!configApp" title="应用独立配置" width="620px" @update:model-value="value => { if (!value) configApp = null; }"><p class="dialog-help">使用与设备配置相同的字段，应用配置优先于设备配置。例：{"maxFps":30,"scrcpyOptions":{"--new-display":"1920x1080/160"}}。也可保存后在偏好设置页编辑。</p><el-input v-model="appSettings" type="textarea" :rows="12" aria-label="应用独立配置 JSON"/><template #footer><el-button @click="configApp = null">取消</el-button><el-button type="primary" @click="saveConfig">保存配置</el-button></template></el-dialog>
</template>
