<script setup>
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { Monitor, Connection, FolderOpened, Setting, Refresh, Document, Menu, VideoCamera } from "@element-plus/icons-vue";
import { listen } from "@tauri-apps/api/event";
import logo from "../src-tauri/icons/icon.png";
import { call, isTauri } from "./lib/api";
import { workspace, controlSerial, run, refresh, reload, batch, splitEndpoint, updateTransfer } from "./lib/workspace";
import DevicesPage from "./components/DevicesPage.vue";
import ControlBar from "./components/ControlBar.vue";
import AppsPanel from "./components/AppsPanel.vue";
import FileBrowser from "./components/FileBrowser.vue";
import TerminalPanel from "./components/TerminalPanel.vue";
import SettingsPanel from "./components/SettingsPanel.vue";
import TaskList from "./components/TaskList.vue";
import RecordingPanel from "./components/RecordingPanel.vue";
const tabs = [ ["devices", "设备管理", Monitor], ["recordings", "录屏", VideoCamera], ["apps", "应用与安装", Menu], ["files", "文件管理", FolderOpened], ["terminal", "终端", Document], ["settings", "偏好设置", Setting] ];
const title = computed(() => tabs.find(t => t[0] === workspace.tab)?.[1] || "设备管理");
const online = computed(() => workspace.devices.filter(d => d.status === "device"));
const active = computed(() => workspace.sessions.filter(s => ["starting", "running"].includes(s.status)));
const needsDevice = computed(() => ["recordings", "apps", "files", "terminal"].includes(workspace.tab));
const visited = ref(new Set(["devices"]));
watch(() => workspace.tab, tab => visited.value.add(tab));
let interval; const unlisteners = [];
watch(online, list => { if (!list.some(d => d.serial === workspace.serial)) workspace.serial = list[0]?.serial || ""; });
onMounted(async () => {
  if (!isTauri()) { workspace.error = "请在桌面应用中使用设备功能。"; return; }
  await run(async () => {
    await reload(); await refresh();
    if (!controlSerial) {
      unlisteners.push(await listen("open-tool", event => { workspace.serial = event.payload.serial; workspace.tab = event.payload.tab; }));
      unlisteners.push(await listen("transfer-update", event => updateTransfer(event.payload)));
      unlisteners.push(await listen("open-recording", event => { workspace.recordingDialog.serial = event.payload.serial; workspace.recordingDialog.visible = true; }));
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
  <div v-if="controlSerial" class="control-shell"><div class="control-title">{{ workspace.devices.find(d => d.serial === controlSerial)?.remark || controlSerial }}</div><ControlBar :serial="controlSerial" floating :disabled="!workspace.devices.some(d => d.serial === controlSerial && d.status === 'device')"/><p v-if="workspace.error" class="error-text">{{ workspace.error }}</p></div>
  <div v-else class="app-shell">
    <aside class="sidebar"><a href="#" class="brand" @click.prevent="workspace.tab = 'devices'"><img :src="logo" alt="Rscrcpy"/><span>Rscrcpy<small>ANDROID WORKSPACE</small></span></a><div class="nav-label">工作空间</div><nav><button v-for="[id,label,icon] in tabs" :key="id" :class="{ selected: workspace.tab === id }" @click="workspace.tab = id"><el-icon><component :is="icon"/></el-icon><span>{{ label }}</span><span v-if="id === 'devices'" class="nav-count">{{ online.length }}</span></button></nav><div class="sidebar-bottom"><div class="service-status"><span class="status-dot" :class="{ healthy: workspace.ready && !workspace.error }"/>{{ workspace.ready ? '桌面服务已连接' : '等待桌面服务' }}</div><p>v{{ workspace.runtime?.version || '0.1.0' }} <span>·</span> Rust + Tauri</p></div></aside>
    <main><header class="page-header"><div><div class="eyebrow">ANDROID WORKSPACE</div><h1>{{ title }}</h1><p>{{ workspace.tab === 'devices' ? '连接、操控和管理 Android 设备。' : workspace.tab === 'settings' ? '全局、设备与应用设置按优先级继承。' : '选择已连接设备开始操作。' }}</p></div><div class="header-actions"><el-button :icon="Refresh" :disabled="!isTauri()" @click="run(refresh)">刷新设备</el-button></div></header>
      <el-alert v-if="workspace.error" class="page-alert" type="error" :closable="false" :title="workspace.error" show-icon/>
      <div v-if="workspace.tab === 'devices'" class="stats"><div class="stat-card"><div class="stat-icon blue"><el-icon><Monitor/></el-icon></div><div><span>设备记录</span><strong>{{ workspace.devices.length }}</strong></div></div><div class="stat-card"><div class="stat-icon green"><el-icon><Connection/></el-icon></div><div><span>在线设备</span><strong>{{ online.length }}</strong></div></div><div class="stat-card"><div class="stat-icon violet"><el-icon><Monitor/></el-icon></div><div><span>投屏窗口</span><strong>{{ active.length }}</strong></div></div></div>
      <div v-if="needsDevice" class="device-picker"><span>当前设备</span><el-select v-model="workspace.serial" placeholder="连接设备后选择" aria-label="当前设备"><el-option v-for="d in online" :key="d.serial" :value="d.serial" :label="`${d.remark || d.model} · ${d.serial}`"/></el-select><el-button :disabled="!workspace.serial" @click="run(() => call('open_control', { serial: workspace.serial }))">浮动控制栏</el-button></div>
      <div v-show="workspace.tab === 'devices'"><DevicesPage/></div>
      <div v-if="workspace.ready && visited.has('apps')" v-show="workspace.tab === 'apps'"><AppsPanel/></div>
      <div v-if="workspace.ready && visited.has('files')" v-show="workspace.tab === 'files'"><FileBrowser/></div>
      <div v-if="workspace.ready && visited.has('terminal')" v-show="workspace.tab === 'terminal'"><TerminalPanel/></div>
      <SettingsPanel v-show="workspace.tab === 'settings'"/>
      <section v-if="active.length && workspace.tab !== 'settings'" class="session-strip"><span>运行中</span><div v-for="s in active" :key="s.id || s.serial"><span :title="s.id || s.serial">{{ s.id || s.serial }}</span><el-button size="small" text type="danger" @click="run(async () => { await call('stop_mirror', { serial: s.id || s.serial }); await refresh(); })">停止</el-button></div></section>
      <RecordingPanel/>
      <TaskList/>
      <footer class="page-footer"><span><span class="status-dot" :class="{ healthy: workspace.ready && !workspace.error }"/>每 3 秒更新设备与投屏状态</span><button :disabled="!workspace.ready" @click="run(() => call('open_output_dir'))"><el-icon><FolderOpened/></el-icon>打开保存目录</button></footer>
    </main>
  </div>
</template>
