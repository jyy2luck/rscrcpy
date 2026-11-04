<script setup>
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { Monitor, FolderOpened, Setting, Refresh, Document, Menu, Plus, List } from "@element-plus/icons-vue";
import { listen } from "@tauri-apps/api/event";
import { themeMode } from "./lib/theme";
import logo from "../src-tauri/icons/icon.png";
import { call, isTauri } from "./lib/api";
import { workspace, controlSerial, run, refresh, reload, batch, splitEndpoint, updateTransfer, updateRecording } from "./lib/workspace";
import DevicesPage from "./components/DevicesPage.vue";
import ControlBar from "./components/ControlBar.vue";
import AppsPanel from "./components/AppsPanel.vue";
import FileBrowser from "./components/FileBrowser.vue";
import TerminalPanel from "./components/TerminalPanel.vue";
import SettingsPanel from "./components/SettingsPanel.vue";
import TaskList from "./components/TaskList.vue";
const tabs = [ ["devices", "设备", Monitor], ["apps", "应用", Menu], ["files", "文件", FolderOpened], ["terminal", "终端", Document], ["settings", "设置", Setting] ];
const devicePage = ref(null);
const settingsPage = ref(null);
function configureApp(serial, app) { settingsPage.value.openScope(serial, app); workspace.tab = "settings"; }
const tasksVisible = ref(false);
const taskCount = computed(() => workspace.tasks.filter(t => ["scanning", "running"].includes(t.status)).length + workspace.recordings.filter(r => ["starting", "recording", "stopping"].includes(r.status)).length);
const title = computed(() => tabs.find(t => t[0] === workspace.tab)?.[1] || "设备管理");
const online = computed(() => workspace.devices.filter(d => d.status === "device"));
const active = computed(() => workspace.sessions.filter(s => ["starting", "running"].includes(s.status)));
const needsDevice = computed(() => ["apps", "files", "terminal"].includes(workspace.tab));
const visited = ref(new Set(["devices"]));
watch(() => workspace.tab, tab => visited.value.add(tab));
let interval; const unlisteners = [];
watch(online, list => { if (!list.some(d => d.serial === workspace.serial)) workspace.serial = list[0]?.serial || ""; });
onMounted(async () => {
  if (!isTauri()) { workspace.error = "请在桌面应用中使用设备功能。"; return; }
  await run(async () => {
    await reload(); await refresh();
    unlisteners.push(await listen("recording-update", event => updateRecording(event.payload)));
    if (!controlSerial) {
      unlisteners.push(await listen("open-tool", event => { workspace.serial = event.payload.serial; workspace.tab = event.payload.tab; }));
      unlisteners.push(await listen("transfer-update", event => updateTransfer(event.payload)));
      if (workspace.runtime.settings.autoConnect) {
        const history = workspace.devices.filter(d => d.connection === "wireless" && d.status === "offline");
        await batch(history, async d => {
          const endpoint = splitEndpoint(d.serial);
          if (endpoint) await call("connect_device", endpoint);
          else {
            const service = (await call("discover_services")).find(s => s.kind === "connect" && d.serial.startsWith(s.name));
            if (service) await call("connect_device", { host: service.host, port: service.port });
          }
        });
        await refresh();
      }
    }
  });
  interval = setInterval(refresh, 3000);
});
onUnmounted(() => { clearInterval(interval); unlisteners.forEach(stop => stop()); });
</script>

<template>
  <div v-if="controlSerial" class="control-shell">
    <div class="control-title">{{ workspace.devices.find(d => d.serial === controlSerial)?.remark || controlSerial }}</div>
    <ControlBar :serial="controlSerial" floating :disabled="!workspace.devices.some(d => d.serial === controlSerial && d.status === 'device')"/>
    <p v-if="workspace.error" class="error-text">{{ workspace.error }}</p>
  </div>
  <div v-else class="app-shell">
    <header class="topbar">
      <a href="#" class="brand" @click.prevent="workspace.tab = 'devices'"><img :src="logo" alt=""/><span><strong>Rscrcpy</strong><small>Android 工作空间</small></span></a>
      <nav class="main-nav" aria-label="工作空间"><button v-for="[id,label,icon] in tabs" :key="id" :class="{ selected: workspace.tab === id }" :aria-current="workspace.tab === id ? 'page' : undefined" @click="workspace.tab = id"><el-icon><component :is="icon"/></el-icon><span>{{ label }}</span></button></nav>
      <div class="top-actions">
        <el-select v-model="themeMode" class="theme-select" aria-label="界面主题"><el-option label="跟随系统" value="system"/><el-option label="浅色" value="light"/><el-option label="深色" value="dark"/></el-select>
        <el-button :icon="List" class="task-trigger" @click="tasksVisible = true">任务 <span class="task-count">{{ taskCount }}</span></el-button>
      </div>
    </header>
    <main class="workspace-main">
      <header class="page-header"><div><div class="heading-line"><h1>{{ workspace.tab === 'devices' ? '设备总览' : title }}</h1><span v-if="workspace.tab === 'devices'" class="muted">{{ workspace.devices.length }} 台设备</span></div><p>{{ workspace.tab === 'devices' ? '所有连接，尽在一处。选择设备查看详情或开始工作。' : workspace.tab === 'settings' ? '全局、设备与应用配置逐级继承，修改后自动保存。' : workspace.tab === 'terminal' ? '本机与设备会话集中管理，切换工具时保持连接。' : '在当前设备上继续工作。' }}</p></div><div class="header-actions"><el-button :icon="Refresh" :disabled="!isTauri()" @click="run(refresh)">刷新</el-button><el-button type="primary" :icon="Plus" :disabled="!workspace.ready" @click="devicePage?.openConnect()">连接设备</el-button></div></header>
      <el-alert v-if="workspace.error" class="page-alert" :type="isTauri() ? 'error' : 'info'" :closable="false" :title="workspace.error" show-icon/>
      <div v-if="needsDevice" class="device-picker"><span>当前设备</span><el-select v-model="workspace.serial" placeholder="连接设备后选择" aria-label="当前设备"><el-option v-for="d in online" :key="d.serial" :value="d.serial" :label="`${d.remark || d.model} · ${d.serial}`"/></el-select><span class="connection-status" :class="{ online: workspace.serial }"><span class="status-dot"/>{{ workspace.serial ? '已连接' : '尚未连接' }}</span><el-button :disabled="!workspace.serial" @click="run(() => call('open_control', { serial: workspace.serial }))">浮动控制栏</el-button></div>
      <div v-show="workspace.tab === 'devices'"><DevicesPage ref="devicePage" @configure="configureApp"/></div>
      <div v-if="workspace.ready && visited.has('apps')" v-show="workspace.tab === 'apps'"><AppsPanel @configure="configureApp"/></div>
      <div v-if="workspace.ready && visited.has('files')" v-show="workspace.tab === 'files'"><FileBrowser/></div>
      <div v-if="workspace.ready && visited.has('terminal')" v-show="workspace.tab === 'terminal'"><TerminalPanel/></div>
      <el-empty v-if="needsDevice && !workspace.ready" description="打开 Rscrcpy 桌面应用后，即可连接设备使用此工具。"/>
      <SettingsPanel ref="settingsPage" v-show="workspace.tab === 'settings'"/>
      <section v-if="active.length && workspace.tab !== 'settings'" class="session-strip" aria-label="运行中的投屏"><span>投屏窗口 {{ active.length }}</span><div v-for="s in active" :key="s.id || s.serial"><span :title="s.id || s.serial">{{ s.id || s.serial }}</span><el-button size="small" text type="danger" @click="run(async () => { await call('stop_mirror', { serial: s.id || s.serial }); await refresh(); })">停止</el-button></div></section>
      <footer class="page-footer"><span><span class="status-dot" :class="{ healthy: workspace.ready && !workspace.error }"/>{{ workspace.ready ? '每 3 秒检测设备状态' : '等待桌面服务' }}<span class="version">v{{ workspace.runtime?.version || '0.1.0' }}</span></span><button :disabled="!workspace.ready" @click="run(() => call('open_output_dir'))"><el-icon><FolderOpened/></el-icon>打开保存目录</button></footer>
    </main>
    <el-drawer v-model="tasksVisible" title="任务中心" size="480px"><TaskList/></el-drawer>
  </div>
</template>
