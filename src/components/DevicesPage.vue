<script setup>
import { computed, onUnmounted, reactive, ref, watch } from "vue";
import { ElMessage, ElMessageBox } from "element-plus";
import { open } from "@tauri-apps/plugin-dialog";
import QRCode from "qrcode";
import ControlBar from "./ControlBar.vue";
import { call } from "../lib/api";
import { workspace, run, confirm, refresh, reload, startMirror, batch, splitEndpoint, launchTransfer, activeRecording, toggleRecording } from "../lib/workspace";
const search = ref(""); const filter = ref("all"); const selected = ref([]); const busy = ref("");
const devices = computed(() => workspace.devices.filter(d => (filter.value === "all" || d.connection === filter.value) && `${d.remark} ${d.model} ${d.serial}`.toLowerCase().includes(search.value.toLowerCase())));
const wirelessVisible = ref(false); const wirelessMode = ref("connect");
const wireless = reactive({ host: "", port: 5555, pairingPort: 37000, code: "" });
const services = ref([]); const qr = ref(""); const qrStatus = ref(""); let qrEpoch = 0; let qrTimer;
const details = reactive({ visible: false, device: null, info: null, image: "" });
const removal = reactive({ visible: false, device: null, target: "" });
const logs = reactive({ visible: false, serial: "" });
const logText = computed(() => [...workspace.sessions, ...workspace.recordings].filter(s => s.serial === logs.serial).map(s => `${s.id || s.serial} · ${s.status}${s.path ? `\n${s.path}` : ""}${s.error ? `\n${s.error}` : ""}\n${s.logs.join("\n")}`).join("\n\n") || "尚无日志");
const active = d => workspace.sessions.filter(s => s.serial === d.serial && ["starting", "running"].includes(s.status));
const statusLabel = d => ({ device: "已连接", offline: "离线", unauthorized: "等待授权", "no-permissions": "无访问权限" }[d.status] || d.status);
async function action(id, fn) { if (busy.value) return; busy.value = id; await run(fn); busy.value = ""; await refresh(); }
function mirror(d) { return action(`mirror:${d.serial}`, async () => { if (active(d).length) { for (const s of active(d)) await call("stop_mirror", { serial: s.id || d.serial }); } else await startMirror(d.serial); }); }
async function editRemark(d) {
  await run(async () => { const { value } = await ElMessageBox.prompt("输入设备备注", "设备备注", { inputValue: d.remark, inputValidator: v => v.length <= 100 || "最多 100 字", confirmButtonText: "保存", cancelButtonText: "取消" }); await call("set_remark", { serial: d.serial, remark: value }); await refresh(); });
}
async function showDetails(d) {
  if (details.image) URL.revokeObjectURL(details.image);
  Object.assign(details, { visible: true, device: d, info: null, image: "" });
  await Promise.allSettled([
    run(async () => { const info = await call("device_details", { serial: d.serial }); if (details.device === d && details.visible) details.info = info; }),
    run(async () => { const png = await call("preview_device", { serial: d.serial }); if (details.device === d && details.visible) details.image = URL.createObjectURL(new Blob([new Uint8Array(png)], { type: "image/png" })); }),
  ]);
}
function reconnect(d) { return action(`connect:${d.serial}`, async () => { const endpoint = splitEndpoint(d.serial); if (endpoint) await call("connect_device", endpoint); else await discoverConnect(); }); }
async function discoverConnect() {
  services.value = await call("discover_services");
  const connectable = services.value.filter(s => s.kind === "connect");
  if (!connectable.length) { ElMessage.info("未发现可连接设备，请打开手机的无线调试，并确保处于同一网络。"); return; }
  await batch(connectable, s => call("connect_device", { host: s.host, port: s.port }));
}
async function connectWireless() {
  await action("wireless", async () => {
    if (wirelessMode.value === "pair") {
      await call("pair_device", { host: wireless.host, port: wireless.pairingPort, code: wireless.code });
      wireless.code = ""; wirelessMode.value = "connect";
      ElMessage.success("配对成功，请填写无线调试首页的连接端口继续连接。");
    } else {
      await call("connect_device", { host: wireless.host, port: wireless.port }); wirelessVisible.value = false; ElMessage.success("连接成功");
    }
  });
}
function stopQr() { qrEpoch++; clearTimeout(qrTimer); }
async function beginQr() {
  stopQr(); const epoch = qrEpoch; qrStatus.value = "请用手机无线调试中的「二维码配对设备」扫描";
  const bytes = crypto.getRandomValues(new Uint32Array(2));
  const name = `ADBQR-rscrcpy-${bytes[0].toString(16)}`; const password = String(100000 + bytes[1] % 900000);
  qr.value = await QRCode.toDataURL(`WIFI:T:ADB;S:${name};P:${password};;`, { width: 220, margin: 2 });
  const deadline = Date.now() + 120000;
  const poll = async () => {
    if (epoch !== qrEpoch || !wirelessVisible.value || wirelessMode.value !== "qr") return;
    try {
      const found = await call("discover_services");
      if (epoch !== qrEpoch) return;
      const service = found.find(s => s.kind === "pair" && s.name.includes(name));
      if (service) {
        qrStatus.value = "正在配对…";
        await call("pair_service", { host: service.host, port: service.port, password });
        if (epoch !== qrEpoch) return;
        qrStatus.value = "配对成功，正在查找连接端口…";
        for (let attempt = 0; attempt < 8 && epoch === qrEpoch; attempt++) {
          const connectable = (await call("discover_services")).find(s => s.kind === "connect" && s.host === service.host);
          if (connectable) { await call("connect_device", { host: connectable.host, port: connectable.port }); wirelessVisible.value = false; ElMessage.success("无线配对并连接成功"); await refresh(); return; }
          await new Promise(resolve => setTimeout(resolve, 1000));
        }
        qrStatus.value = "配对成功，可切换到手动连接填写连接端口。"; return;
      }
    } catch (error) { if (epoch !== qrEpoch) return; qrStatus.value = String(error); }
    if (Date.now() < deadline) qrTimer = setTimeout(poll, 1500); else qrStatus.value = "二维码已超时，请刷新后重试。";
  };
  poll();
}
watch([wirelessVisible, wirelessMode], ([visible, mode]) => { stopQr(); if (visible && mode === "qr") run(beginQr); });
async function batchAction(type) {
  const items = [...selected.value];
  await action(`batch:${type}`, async () => {
    if (type === "delete") { await confirm(`删除 ${items.length} 台离线设备的记录及其配置？`); await batch(items, d => call("forget_device", { serial: d.serial, migrateTo: null })); }
    else if (type === "install" || type === "upload") {
      const files = await open({ multiple: true, filters: type === "install" ? [{ name: "APK", extensions: ["apk"] }] : [] });
      if (!files?.length) return;
      let destination = "";
      if (type === "upload") destination = (await ElMessageBox.prompt("输入设备目标目录", "批量推送文件", { inputValue: "/sdcard/Download", confirmButtonText: "开始", cancelButtonText: "取消" })).value;
      await batch(items, d => launchTransfer({ serial: d.serial, direction: type === "install" ? "install" : "upload", sources: files, destination, overwrite: false }, true));
    } else await batch(items, d => type === "mirror" ? startMirror(d.serial) : call("screenshot", { serial: d.serial }));
    await reload();
  });
}
function remove(d) { Object.assign(removal, { visible: true, device: d, target: "" }); }
async function forget() {
  await action("forget", async () => {
    await confirm(removal.target ? "将旧设备配置合并到目标设备（同名项以旧配置为准），然后删除旧记录？" : "删除设备历史及其独立配置？");
    await call("forget_device", { serial: removal.device.serial, migrateTo: removal.target || null }); removal.visible = false; await reload();
  });
}
onUnmounted(() => { stopQr(); if (details.image) URL.revokeObjectURL(details.image); });
</script>

<template>
  <div class="device-panel">
    <div class="panel-toolbar"><el-radio-group v-model="filter" size="small"><el-radio-button value="all">全部</el-radio-button><el-radio-button value="usb">USB</el-radio-button><el-radio-button value="wireless">无线</el-radio-button></el-radio-group><div class="toolbar-actions"><el-input v-model="search" clearable placeholder="搜索备注、型号或序列号" aria-label="搜索设备" /><el-button :disabled="!workspace.ready" @click="wirelessVisible = true">添加无线设备</el-button><el-button :disabled="!!busy || !workspace.ready" @click="action('discover', discoverConnect)">发现并连接</el-button></div></div>
    <div v-if="selected.length" class="batch-bar"><span>已选 {{ selected.length }} 台</span><el-button v-for="[type,label] in [['mirror','批量投屏'],['screenshot','批量截图'],['install','批量安装'],['upload','批量推送']]" :key="type" size="small" :disabled="!!busy || selected.some(d => d.status !== 'device')" @click="batchAction(type)">{{ label }}</el-button><el-button size="small" type="danger" :disabled="!!busy || selected.some(d => d.status !== 'offline')" @click="batchAction('delete')">删除历史</el-button></div>
    <el-table :data="devices" row-key="serial" @selection-change="selected = $event" empty-text="暂无设备，请连接 USB 或添加无线设备。">
      <el-table-column type="selection" width="40" reserve-selection />
      <el-table-column type="expand"><template #default="{ row }"><ControlBar :serial="row.serial" :disabled="row.status !== 'device'" /></template></el-table-column>
      <el-table-column label="设备" min-width="170"><template #default="{ row }"><button class="text-button device-name" :disabled="row.status !== 'device'" @click="showDetails(row)">{{ row.remark || row.model }}</button><div class="serial">{{ row.serial }}</div><button class="text-button muted" @click="editRemark(row)">编辑备注</button></template></el-table-column>
      <el-table-column label="连接" width="90"><template #default="{ row }">{{ row.connection === 'usb' ? 'USB' : '无线' }}</template></el-table-column>
      <el-table-column label="状态" width="100"><template #default="{ row }"><el-tag :type="row.status === 'device' ? 'success' : 'warning'">{{ statusLabel(row) }}</el-tag></template></el-table-column>
      <el-table-column label="操作" min-width="400"><template #default="{ row }"><div class="row-actions"><el-button size="small" :type="active(row).length ? 'danger' : 'primary'" :disabled="!!busy || row.status !== 'device'" @click="mirror(row)">{{ active(row).length ? '停止投屏' : '开始投屏' }}</el-button><el-button size="small" :type="activeRecording(row.serial) ? 'danger' : 'default'" :loading="!!workspace.recordingBusy[row.serial]" :disabled="!!workspace.recordingBusy[row.serial] || (!activeRecording(row.serial) && row.status !== 'device') || activeRecording(row.serial)?.status === 'stopping'" @click="run(() => toggleRecording(row.serial))">{{ activeRecording(row.serial) ? activeRecording(row.serial).status === 'stopping' ? '正在保存…' : '停止录屏' : '录屏' }}</el-button><el-button size="small" :disabled="row.status !== 'device'" @click="run(() => call('open_control', { serial: row.serial }))">控制栏</el-button><el-dropdown trigger="click" @command="command => command()"><el-button size="small">更多 ▾</el-button><template #dropdown><el-dropdown-menu><el-dropdown-item :command="() => { logs.serial = row.serial; logs.visible = true; }">投屏／录屏日志</el-dropdown-item><el-dropdown-item v-if="row.status === 'device' && row.connection === 'usb'" :command="() => action('wireless', () => call('enable_wireless', { serial: row.serial }))">切换无线连接</el-dropdown-item><el-dropdown-item v-if="row.connection === 'wireless' && row.status !== 'offline'" :command="() => action('disconnect', () => call('disconnect_device', { serial: row.serial }))">断开连接</el-dropdown-item><el-dropdown-item v-if="row.connection === 'wireless' && row.status === 'offline'" :command="() => reconnect(row)">重新连接</el-dropdown-item><el-dropdown-item v-if="row.status === 'offline'" :command="() => remove(row)">删除历史／迁移配置</el-dropdown-item></el-dropdown-menu></template></el-dropdown></div></template></el-table-column>
    </el-table>
  </div>
  <el-dialog v-model="wirelessVisible" title="无线设备" width="560px" @closed="stopQr"><el-tabs v-model="wirelessMode"><el-tab-pane name="connect" label="手动连接"/><el-tab-pane name="pair" label="配对码"/><el-tab-pane name="qr" label="二维码"/></el-tabs><div v-if="wirelessMode === 'qr'" class="qr-panel"><img v-if="qr" :src="qr" alt="Android 无线调试配对二维码"/><p>{{ qrStatus }}</p><el-button @click="run(beginQr)">刷新二维码</el-button></div><el-form v-else label-position="top" @submit.prevent="connectWireless"><el-form-item label="手机 IP／主机名"><el-input v-model="wireless.host" placeholder="192.168.1.10" /></el-form-item><el-form-item :label="wirelessMode === 'pair' ? '配对端口（配对弹窗）' : '连接端口（无线调试首页）'"><el-input-number v-if="wirelessMode === 'pair'" v-model="wireless.pairingPort" :min="1" :max="65535"/><el-input-number v-else v-model="wireless.port" :min="1" :max="65535"/></el-form-item><el-form-item v-if="wirelessMode === 'pair'" label="6 位配对码"><el-input v-model="wireless.code" maxlength="6" autocomplete="off"/></el-form-item><p class="dialog-help">手机和电脑应位于同一网络。配对端口与连接端口通常不同。</p><el-button type="primary" native-type="submit" :loading="busy === 'wireless'">{{ wirelessMode === 'pair' ? '配对' : '连接' }}</el-button></el-form></el-dialog>
  <el-dialog v-model="details.visible" :title="details.device?.remark || details.device?.model || '设备详情'" width="600px"><div v-if="details.info" class="device-details"><span>{{ details.info.manufacturer }} · Android {{ details.info.androidVersion }}</span><span>电量 {{ details.info.battery }}%</span><span>物理序列号 {{ details.info.physicalSerial }}</span></div><img v-if="details.image" :src="details.image" class="device-preview" alt="设备当前屏幕"/><el-empty v-else description="正在获取屏幕预览…"/></el-dialog>
  <el-dialog v-model="removal.visible" title="删除历史设备" width="500px"><p>可以将独立配置迁移到另一条设备记录，例如同一手机的新无线地址。</p><el-select v-model="removal.target" clearable placeholder="不迁移，直接删除" style="width:100%"><el-option v-for="d in workspace.devices.filter(d => d.serial !== removal.device?.serial)" :key="d.serial" :value="d.serial" :label="`${d.remark || d.model} · ${d.serial}`"/></el-select><template #footer><el-button @click="removal.visible = false">取消</el-button><el-button type="danger" @click="forget">确认删除</el-button></template></el-dialog>
  <el-dialog v-model="logs.visible" title="投屏／录屏日志" width="760px"><pre class="log-output">{{ logText }}</pre></el-dialog>
</template>
