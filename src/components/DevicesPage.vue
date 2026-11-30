<script setup>
import { computed, h, onUnmounted, reactive, ref, watch } from "vue";
import { ElMessage, ElMessageBox } from "element-plus";
import { open } from "@tauri-apps/plugin-dialog";
import QRCode from "qrcode";
import { Cellphone, Search, InfoFilled, EditPen } from "@element-plus/icons-vue";
import ControlBar from "./ControlBar.vue";
import { call } from "../lib/api";
import { workspace, run, confirm, refresh, reload, startMirror, openTool, batch, splitEndpoint, launchTransfer, activeRecording, toggleRecording } from "../lib/workspace";
const emit = defineEmits(["configure"]);
const connectionFilter = ref("all");
const search = ref(""); const filter = ref("all"); const selected = ref([]); const busy = ref("");
const table = ref(null); const inspectedSerial = ref("");
const inspected = computed(() => workspace.devices.find(d => d.serial === inspectedSerial.value));
const selectedDevices = computed(() => workspace.devices.filter(d => selected.value.some(s => s.serial === d.serial)));
const onlineSelected = computed(() => selectedDevices.value.filter(d => d.status === "device"));
const filters = [["all", "全部"], ["device", "已连接"], ["unauthorized", "待授权"], ["offline", "离线"]];
const devices = computed(() => workspace.devices.filter(d => (filter.value === "all" || d.status === filter.value) && (connectionFilter.value === "all" || d.connection === connectionFilter.value) && `${d.remark} ${d.model} ${d.serial}`.toLowerCase().includes(search.value.toLowerCase())));
const wirelessVisible = ref(false); const wirelessMode = ref("connect");
const wireless = reactive({ host: "", port: 5555, pairingPort: 37000, code: "" });
const services = ref([]); const qr = ref(""); const qrStatus = ref(""); let qrEpoch = 0; let qrTimer;
const details = reactive({ serial: "", info: null, image: "", loading: false }); let previewEpoch = 0;
watch(() => workspace.devices, list => { if (!list.some(d => d.serial === inspectedSerial.value)) inspectedSerial.value = list.find(d => d.serial === workspace.serial)?.serial || list[0]?.serial || ""; });
watch(inspectedSerial, () => { previewEpoch++; if (details.image) URL.revokeObjectURL(details.image); Object.assign(details, { serial: "", info: null, image: "", loading: false }); });
function inspect(d) { inspectedSerial.value = d.serial; if (d.status === "device") workspace.serial = d.serial; }
function openConnect() { wirelessVisible.value = true; }
defineExpose({ openConnect });
const removal = reactive({ visible: false, device: null, target: "" });
const logs = reactive({ visible: false, serial: "" });
const logText = computed(() => [...workspace.sessions, ...workspace.recordings].filter(s => s.serial === logs.serial).map(s => `${s.id || s.serial} · ${s.status}${s.path ? `\n${s.path}` : ""}${s.error ? `\n${s.error}` : ""}\n${s.logs.join("\n")}`).join("\n\n") || "尚无日志");
const active = d => workspace.sessions.filter(s => s.serial === d.serial && ["starting", "running"].includes(s.status));
const statusLabel = d => ({ device: "已连接", offline: "离线", unauthorized: "等待授权", "no-permissions": "无访问权限" }[d.status] || d.status);
async function action(id, fn) { if (busy.value) return; busy.value = id; await run(fn); busy.value = ""; await refresh(); }
function mirror(d) { return action(`mirror:${d.serial}`, async () => { if (active(d).length) { for (const s of active(d)) await call("stop_mirror", { serial: s.id || d.serial }); } else await startMirror(d.serial); }); }
function screenshot(d) {
  return action(`screenshot:${d.serial}`, async () => {
    const path = await call("screenshot", { serial: d.serial });
    ElMessage.success({ customClass: "screenshot-message", message: h("div", { class: "screenshot-result" }, [
      h("div", [h("strong", "截图已保存"), h("div", { class: "screenshot-path", title: path }, path)]),
      h("button", { class: "text-button", onClick: () => run(() => call("open_output_dir", { serial: d.serial })) }, "打开文件夹"),
    ]), duration: 5000, showClose: true });
  });
}
async function editRemark(d) {
  await run(async () => { const { value } = await ElMessageBox.prompt("输入设备备注", "设备备注", { inputValue: d.remark, inputValidator: v => v.length <= 100 || "最多 100 字", confirmButtonText: "保存", cancelButtonText: "取消" }); await call("set_remark", { serial: d.serial, remark: value }); await refresh(); });
}
async function showDetails(d) {
  const epoch = ++previewEpoch;
  if (details.image) URL.revokeObjectURL(details.image);
  Object.assign(details, { serial: d.serial, info: null, image: "", loading: true });
  await Promise.allSettled([
    run(async () => { const info = await call("device_details", { serial: d.serial }); if (epoch === previewEpoch) details.info = info; }),
    run(async () => { const png = await call("preview_device", { serial: d.serial }); if (epoch === previewEpoch) details.image = URL.createObjectURL(new Blob([new Uint8Array(png)], { type: "image/png" })); }),
  ]);
  if (epoch === previewEpoch) details.loading = false;
}
function reconnect(d) { return action(`connect:${d.serial}`, async () => { const endpoint = splitEndpoint(d.serial); if (endpoint) await call("connect_device", endpoint); else await discoverConnect(); }); }
async function discoverConnect() {
  services.value = await call("discover_services");
  const connectable = services.value.filter(s => s.kind === "connect");
  if (!connectable.length) { ElMessage.info("未发现可连接设备，请打开手机的无线调试，并确保处于同一网络。"); return; }
  await batch(connectable, s => call("connect_device", { host: s.host, port: s.port }));
}
async function connectWireless() {
  if (!wireless.host.trim()) { ElMessage.warning("请输入手机 IP 或主机名"); return; }
  const port = wirelessMode.value === "pair" ? wireless.pairingPort : wireless.port;
  if (!Number.isInteger(port) || port < 1 || port > 65535) { ElMessage.warning("端口应为 1–65535 的整数"); return; }
  if (wirelessMode.value === "pair" && !/^\d{6}$/.test(wireless.code)) { ElMessage.warning("请输入 6 位数字配对码"); return; }
  wireless.host = wireless.host.trim();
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
  const items = type === "delete" ? selectedDevices.value.filter(d => d.status === "offline") : onlineSelected.value;
  if (!items.length) return;
  const skipped = selectedDevices.value.length - items.length;
  if (skipped) ElMessage.info(`已跳过 ${skipped} 台离线或未授权设备`);
  await action(`batch:${type}`, async () => {
    if (type === "delete") { await confirm(`删除 ${items.length} 台离线设备的记录及其配置？`); await batch(items, d => call("forget_device", { serial: d.serial, migrateTo: null })); }
    else if (type === "install" || type === "upload") {
      const files = await open({ multiple: true, filters: type === "install" ? [{ name: "APK", extensions: ["apk"] }] : [] });
      if (!files?.length) return;
      let destination = "";
      if (type === "upload") destination = (await ElMessageBox.prompt("输入设备目标目录", "批量推送文件", { inputValue: "/sdcard/Download", confirmButtonText: "开始", cancelButtonText: "取消" })).value;
      await batch(items, d => launchTransfer({ serial: d.serial, direction: type === "install" ? "install" : "upload", sources: files, destination, overwrite: false }, true));
    } else await batch(items, d => type === "mirror" ? startMirror(d.serial) : call("screenshot", { serial: d.serial }));
    await reload(); table.value?.clearSelection();
  });
}
function remove(d) { Object.assign(removal, { visible: true, device: d, target: "" }); }
async function forget() {
  await action("forget", async () => {
    await confirm(removal.target ? "将旧设备配置合并到目标设备（同名项以旧配置为准），然后删除旧记录？" : "删除设备历史及其独立配置？");
    await call("forget_device", { serial: removal.device.serial, migrateTo: removal.target || null }); removal.visible = false; await reload();
  });
}
onUnmounted(() => { previewEpoch++; stopQr(); if (details.image) URL.revokeObjectURL(details.image); });
</script>

<template>
  <div class="fleet-layout">
    <section class="fleet-main">
      <div class="device-panel">
        <div class="panel-toolbar fleet-toolbar">
          <div class="filter-tabs" aria-label="设备状态筛选"><button v-for="[id,label] in filters" :key="id" :class="{ selected: filter === id }" :aria-pressed="filter === id" @click="filter = id">{{ label }} <span>{{ workspace.devices.filter(d => id === 'all' || d.status === id).length }}</span></button></div>
          <div class="fleet-search"><el-select v-model="connectionFilter" aria-label="连接方式筛选"><el-option label="所有连接" value="all"/><el-option label="USB" value="usb"/><el-option label="无线" value="wireless"/></el-select><el-input v-model="search" :prefix-icon="Search" clearable placeholder="搜索设备或地址" aria-label="搜索设备" class="device-search"/></div>
        </div>
        <el-table ref="table" :data="devices" row-key="serial" :row-class-name="({ row }) => row.serial === inspectedSerial ? 'inspected-row' : ''" @selection-change="selected = $event" @row-click="inspect">
          <el-table-column type="selection" width="48" reserve-selection/>
          <el-table-column label="设备名称 / 标识" min-width="225"><template #default="{ row }"><div class="device-identity"><span class="phone-glyph"><el-icon><Cellphone/></el-icon></span><div><div class="device-name-line"><button class="text-button device-name" @click.stop="inspect(row)">{{ row.remark || row.model || 'Android 设备' }}</button><el-button text circle :icon="EditPen" class="device-remark-button" aria-label="修改设备备注" title="修改设备备注" @click.stop="editRemark(row)"/></div><div class="serial">{{ row.serial }}</div></div></div></template></el-table-column>
          <el-table-column label="连接方式" width="105"><template #default="{ row }">{{ row.connection === 'usb' ? 'USB' : '无线' }}<div class="subline">{{ row.connection === 'usb' ? '数据线连接' : '局域网连接' }}</div></template></el-table-column>
          <el-table-column label="状态" width="115"><template #default="{ row }"><span class="connection-status" :class="row.status === 'device' ? 'online' : row.status === 'offline' ? '' : 'warning'"><span class="status-dot"/>{{ statusLabel(row) }}</span><div v-if="activeRecording(row.serial)" class="subline recording-state">{{ activeRecording(row.serial).status === 'stopping' ? '录屏保存中' : '正在录屏' }}</div><div v-else-if="active(row).length" class="subline">投屏运行中</div></template></el-table-column>
          <el-table-column label="操作" width="120" align="right"><template #default="{ row }"><el-button v-if="row.status === 'device'" :disabled="!!busy" @click.stop="mirror(row)">{{ active(row).length ? '停止投屏' : '投屏' }}</el-button><el-button v-else-if="row.status === 'offline' && row.connection === 'wireless'" :disabled="!!busy" @click.stop="reconnect(row)">重试</el-button><el-button v-else @click.stop="inspect(row)">{{ row.status === 'offline' ? '查看' : '授权指引' }}</el-button></template></el-table-column>
          <template #empty><div class="table-empty"><el-icon><Cellphone/></el-icon><h2>{{ workspace.devices.length ? '没有匹配的设备' : '连接第一台 Android 设备' }}</h2><p>{{ workspace.devices.length ? '试试其他状态或搜索关键词。' : '使用 USB 数据线连接并允许调试，或通过无线调试配对。' }}</p><el-button v-if="!workspace.devices.length" :disabled="!workspace.ready" type="primary" @click="openConnect">连接设备</el-button></div></template>
        </el-table>
        <div class="table-note"><span>设备列表 {{ devices.length }} / {{ workspace.devices.length }}</span><span>每 3 秒检测连接状态</span></div>
      </div>
      <div v-if="selectedDevices.length" class="batch-bar" aria-label="设备批量操作"><div><strong>已选 {{ selectedDevices.length }} 台</strong><small>{{ onlineSelected.length }} 台可操作</small></div><el-button v-for="[type,label] in [['mirror','投屏'],['screenshot','截图'],['install','安装 APK'],['upload','推送文件']]" :key="type" :disabled="!!busy || !onlineSelected.length" @click="batchAction(type)">{{ label }}</el-button><el-button type="danger" :disabled="!!busy || selectedDevices.some(d => d.status !== 'offline')" @click="batchAction('delete')">删除历史</el-button><el-button text @click="table?.clearSelection()">取消选择</el-button></div>
      <div class="connection-guide"><el-icon><InfoFilled/></el-icon><div><strong>第一次连接 Android 设备？</strong><p>在开发者选项中开启 USB 调试，连接后在手机上允许授权。无线连接需处于同一网络。</p><button class="text-button" :disabled="!workspace.ready || !!busy" @click="action('discover', discoverConnect)">发现并连接无线设备</button></div></div>
    </section>
    <aside class="device-inspector" aria-label="设备检查器">
      <template v-if="inspected">
        <header class="inspector-head"><div><div class="device-name-line"><h2>{{ inspected.remark || inspected.model || 'Android 设备' }}</h2><el-button text circle :icon="EditPen" class="device-remark-button" aria-label="修改设备备注" title="修改设备备注" @click="editRemark(inspected)"/></div><p>{{ inspected.model }} / {{ inspected.connection === 'usb' ? 'USB 连接' : '无线连接' }}</p></div><span class="connection-status" :class="{ online: inspected.status === 'device', warning: inspected.status !== 'device' && inspected.status !== 'offline' }"><span class="status-dot"/>{{ statusLabel(inspected) }}</span></header>
        <section class="inspector-section">
          <div v-if="inspected.status === 'device'" class="preview-surface"><img v-if="details.image" :src="details.image" alt="设备屏幕截图预览"/><div v-else><el-icon><Cellphone/></el-icon><p>{{ details.loading ? '正在获取屏幕…' : '查看当前设备画面' }}</p></div></div>
          <el-button v-if="inspected.status === 'device'" text class="preview-refresh" :loading="details.loading" @click="showDetails(inspected)">{{ details.image ? '刷新截图预览' : '获取屏幕预览' }}</el-button>
          <div v-else class="recovery-note"><h3>{{ inspected.status === 'unauthorized' ? '请在手机上允许调试' : inspected.status === 'offline' ? '设备当前离线' : '设备访问受限' }}</h3><p>{{ inspected.status === 'unauthorized' ? '解锁手机，勾选始终允许此计算机，再点击允许。完成后会自动更新。' : inspected.status === 'offline' ? '检查数据线或无线调试状态后重新连接，设备配置会继续保留。' : '检查系统的 USB 访问权限与手机调试设置后刷新设备。' }}</p><el-button :disabled="!!busy" @click="inspected.connection === 'wireless' && inspected.status === 'offline' ? reconnect(inspected) : run(refresh)">{{ inspected.connection === 'wireless' && inspected.status === 'offline' ? '重新连接' : '检查授权状态' }}</el-button></div>
          <div class="inspector-actions"><el-button class="wide" type="primary" :disabled="!!busy || inspected.status !== 'device'" @click="mirror(inspected)">{{ active(inspected).length ? '停止投屏' : '开始投屏' }}</el-button><el-button :type="activeRecording(inspected.serial) ? 'danger' : 'default'" :loading="!!workspace.recordingBusy[inspected.serial]" :disabled="!!workspace.recordingBusy[inspected.serial] || (!activeRecording(inspected.serial) && inspected.status !== 'device') || activeRecording(inspected.serial)?.status === 'stopping'" @click="run(() => toggleRecording(inspected.serial))">{{ activeRecording(inspected.serial) ? activeRecording(inspected.serial).status === 'stopping' ? '正在保存…' : '停止录屏' : '开始录屏' }}</el-button><el-button :loading="busy === `screenshot:${inspected.serial}`" :disabled="!!busy || inspected.status !== 'device'" @click="screenshot(inspected)">{{ busy === `screenshot:${inspected.serial}` ? '截图中…' : '截图' }}</el-button><el-button class="wide" :disabled="inspected.status !== 'device'" @click="run(() => call('open_control', { serial: inspected.serial }))">浮动控制栏</el-button></div>
          <p class="inspector-caption">投屏将在独立 scrcpy 窗口打开。预览为截图，录屏停止后请等待保存完成。</p>
        </section>
        <section class="inspector-section"><div class="inline-heading"><h3>设备属性</h3><el-button text @click="emit('configure', inspected.serial)">配置</el-button></div><dl class="device-properties"><div><dt>序列号 / 地址</dt><dd>{{ inspected.serial }}</dd></div><div><dt>连接方式</dt><dd>{{ inspected.connection === 'usb' ? 'USB' : '无线调试' }}</dd></div><template v-if="details.info"><div><dt>系统</dt><dd>Android {{ details.info.androidVersion }}</dd></div><div><dt>制造商</dt><dd>{{ details.info.manufacturer }}</dd></div><div><dt>电量</dt><dd>{{ details.info.battery }}%</dd></div><div><dt>物理序列号</dt><dd>{{ details.info.physicalSerial }}</dd></div></template></dl><div class="inspector-tools"><el-button v-for="[tab,label] in [['apps','应用'],['files','文件'],['terminal','终端']]" :key="tab" :disabled="inspected.status !== 'device'" @click="openTool(tab, inspected.serial)">{{ label }}</el-button></div></section>
        <section class="inspector-section"><el-collapse><el-collapse-item title="更多设备控制" name="control"><ControlBar :key="inspected.serial" :serial="inspected.serial" :disabled="inspected.status !== 'device'"/></el-collapse-item></el-collapse><div class="inspector-more"><el-button text @click="logs.serial = inspected.serial; logs.visible = true">投屏／录屏日志</el-button><el-button v-if="inspected.status === 'device' && inspected.connection === 'usb'" text :disabled="!!busy" @click="action('wireless', () => call('enable_wireless', { serial: inspected.serial }))">切换无线连接</el-button><el-button v-if="inspected.connection === 'wireless' && inspected.status !== 'offline'" text type="danger" :disabled="!!busy" @click="action('disconnect', () => call('disconnect_device', { serial: inspected.serial }))">断开连接</el-button><el-button v-if="inspected.status === 'offline'" text type="danger" @click="remove(inspected)">删除历史／迁移配置</el-button></div></section>
      </template>
      <div v-else class="inspector-empty"><el-icon><Cellphone/></el-icon><h2>设备检查器</h2><p>选择一台设备，查看连接状态、屏幕预览和常用控制。</p></div>
    </aside>
  </div>
  <el-dialog append-to-body v-model="wirelessVisible" title="连接 Android 设备" width="560px" @closed="stopQr"><el-tabs v-model="wirelessMode"><el-tab-pane name="usb" label="USB 连接"/><el-tab-pane name="connect" label="手动连接"/><el-tab-pane name="pair" label="配对码"/><el-tab-pane name="qr" label="二维码"/></el-tabs><div v-if="wirelessMode === 'usb'" class="usb-guide"><h3>用数据线连接手机</h3><ol><li>在手机开发者选项中开启「USB 调试」。</li><li>使用支持数据传输的 USB 线连接电脑。</li><li>解锁手机，点击「允许 USB 调试」。</li></ol><p>设备会自动显示在列表中；未授权时请检查手机提示。</p><el-button @click="run(refresh)">重新检测</el-button></div><div v-else-if="wirelessMode === 'qr'" class="qr-panel"><img v-if="qr" :src="qr" alt="Android 无线调试配对二维码"/><p>{{ qrStatus }}</p><el-button @click="run(beginQr)">刷新二维码</el-button></div><el-form v-else label-position="top" @submit.prevent="connectWireless"><el-form-item label="手机 IP／主机名"><el-input v-model="wireless.host" aria-label="手机 IP 或主机名" placeholder="192.168.1.10" /></el-form-item><el-form-item :label="wirelessMode === 'pair' ? '配对端口（配对弹窗）' : '连接端口（无线调试首页）'"><el-input-number v-if="wirelessMode === 'pair'" v-model="wireless.pairingPort" aria-label="配对端口" :min="1" :max="65535"/><el-input-number v-else v-model="wireless.port" aria-label="连接端口" :min="1" :max="65535"/></el-form-item><el-form-item v-if="wirelessMode === 'pair'" label="6 位配对码"><el-input v-model="wireless.code" aria-label="6 位配对码" maxlength="6" autocomplete="off"/></el-form-item><p class="dialog-help">手机和电脑应位于同一网络。配对端口与连接端口通常不同。</p><el-button type="primary" native-type="submit" :loading="busy === 'wireless'">{{ wirelessMode === 'pair' ? '配对' : '连接' }}</el-button></el-form></el-dialog>
  <el-dialog append-to-body v-model="removal.visible" title="删除历史设备" width="500px"><p>可以将独立配置迁移到另一条设备记录，例如同一手机的新无线地址。</p><el-select v-model="removal.target" clearable placeholder="不迁移，直接删除" style="width:100%"><el-option v-for="d in workspace.devices.filter(d => d.serial !== removal.device?.serial)" :key="d.serial" :value="d.serial" :label="`${d.remark || d.model} · ${d.serial}`"/></el-select><template #footer><el-button @click="removal.visible = false">取消</el-button><el-button type="danger" @click="forget">确认删除</el-button></template></el-dialog>
  <el-dialog append-to-body v-model="logs.visible" title="投屏／录屏日志" width="760px"><pre class="log-output">{{ logText }}</pre></el-dialog>
</template>
