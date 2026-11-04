<script setup>
import { computed, onUnmounted, reactive, ref, watch } from "vue";
import { ElMessage } from "element-plus";
import { call } from "../lib/api";
import { workspace, run, refresh, activeRecording, toggleRecording } from "../lib/workspace";

const dialog = workspace.recordingDialog;
const form = reactive({ format: "mp4", audio: true, orientation: 0, timeLimit: 0, videoPlayback: true, audioPlayback: true });
const loading = ref(false); const saving = ref(false); const directory = ref(""); const log = ref(null);
const now = ref(Math.floor(Date.now() / 1000));
const timer = setInterval(() => { now.value = Math.floor(Date.now() / 1000); }, 1000);
onUnmounted(() => clearInterval(timer));
const active = recording => ["starting", "recording", "stopping"].includes(recording.status);
const shown = computed(() => workspace.tab === "recordings" ? workspace.recordings : workspace.recordings.filter(active));
const statuses = { starting: "准备录屏", recording: "录制中", stopping: "正在保存", completed: "已保存", error: "未正常完成" };
const online = computed(() => workspace.devices.some(d => d.serial === dialog.serial && d.status === "device"));
const deviceName = serial => { const device = workspace.devices.find(d => d.serial === serial); return device?.remark || device?.model || serial; };
function duration(recording) {
  const seconds = recording.status === "recording" ? Math.max(0, now.value - recording.startedAt) : recording.durationSeconds;
  return `${Math.floor(seconds / 3600).toString().padStart(2, "0")}:${Math.floor(seconds / 60 % 60).toString().padStart(2, "0")}:${(seconds % 60).toString().padStart(2, "0")}`;
}
const size = bytes => bytes >= 1024 * 1024 ? `${(bytes / 1024 / 1024).toFixed(1)} MiB` : `${Math.ceil(bytes / 1024)} KiB`;
let epoch = 0;
watch(() => [dialog.visible, dialog.serial], async ([visible, serial]) => {
  const current = ++epoch;
  if (!visible) return;
  loading.value = true;
  directory.value = "";
  await run(async () => {
    const settings = await call("get_settings", { serial, app: null });
    if (current !== epoch) return;
    const options = settings.scrcpyOptions || {};
    Object.assign(form, {
      format: ["mp4", "mkv"].includes(options["--record-format"]) ? options["--record-format"] : "mp4",
      audio: settings.audio,
      orientation: Number(options["--record-orientation"] || 0),
      timeLimit: Number(options["--time-limit"] || 0),
      videoPlayback: !options["--no-video-playback"], audioPlayback: !options["--no-audio-playback"],
    });
    directory.value = settings.saveDir;
  });
  if (current === epoch) loading.value = false;
});
async function start() {
  saving.value = true;
  await run(async () => {
    await call("start_recording", { request: { serial: dialog.serial, ...form } });
    dialog.visible = false;
    workspace.tab = "recordings";
    workspace.serial = dialog.serial;
    await refresh();
  });
  saving.value = false;
}
function copyPath(id) { run(async () => { await call("copy_recording_path", { id }); ElMessage.success("录屏路径已复制"); }); }
</script>

<template>
  <section v-if="workspace.tab === 'recordings' || shown.length" class="settings-card recording-panel">
    <div class="section-heading inline-heading"><div><h2>录屏</h2><p>支持边投屏边录和后台录制，停止后自动保存。声音是否可用取决于设备及应用。</p></div><el-button v-if="workspace.tab === 'recordings'" type="primary" :disabled="!workspace.serial || !!activeRecording(workspace.serial)" @click="run(() => toggleRecording(workspace.serial))">新建录屏</el-button><el-button v-else text @click="workspace.tab = 'recordings'">全部录屏</el-button></div>
    <el-empty v-if="!shown.length" description="连接设备后点击「新建录屏」，或使用设备行和控制栏中的「录屏」。"/>
    <article v-for="recording in shown" :key="recording.id" class="recording-row">
      <div class="recording-info"><strong><el-tag :type="recording.status === 'error' ? 'warning' : active(recording) ? 'danger' : 'success'">{{ statuses[recording.status] }}</el-tag> {{ deviceName(recording.serial) }}</strong><span>{{ duration(recording) }} · {{ size(recording.bytes) }}</span><span class="recording-path">{{ recording.path }}</span><span v-if="recording.error" class="error-text">{{ recording.error }}</span></div>
      <div class="row-actions"><el-button v-if="active(recording)" type="danger" :loading="recording.status === 'stopping'" @click="run(async () => { await call('stop_recording', { id: recording.id }); await refresh(); })">{{ recording.status === 'stopping' ? '正在保存' : '停止并保存' }}</el-button><template v-else><el-button :disabled="!recording.bytes" @click="run(() => call('open_recording', { id: recording.id, reveal: false }))">打开视频</el-button><el-button @click="run(() => call('open_recording', { id: recording.id, reveal: true }))">定位文件</el-button><el-button @click="copyPath(recording.id)">复制路径</el-button></template><el-button text @click="log = recording">日志</el-button></div>
    </article>
    <p v-if="workspace.tab === 'recordings'" class="form-help">记录保留在本次运行中，视频文件会持续保存在指定目录。退出应用时会等待正在录制的视频保存。</p>
  </section>
  <el-dialog v-model="dialog.visible" title="开始录屏" width="560px" :close-on-click-modal="false">
    <p>{{ deviceName(dialog.serial) }}</p>
    <el-form v-loading="loading" label-position="top" @submit.prevent="start">
      <div class="recording-options"><el-form-item label="视频格式"><el-select v-model="form.format" aria-label="录屏视频格式"><el-option label="MP4（推荐）" value="mp4"/><el-option label="MKV" value="mkv"/></el-select></el-form-item><el-form-item label="录制方向"><el-select v-model="form.orientation" aria-label="录制方向"><el-option v-for="angle in [0,90,180,270]" :key="angle" :label="`${angle}°`" :value="angle"/></el-select></el-form-item><el-form-item label="最长时长（秒，0 为不限）"><el-input-number v-model="form.timeLimit" :min="0" :max="86400" :precision="0" aria-label="录屏最长时长"/></el-form-item></div>
      <div class="recording-options"><el-checkbox v-model="form.audio">录制声音</el-checkbox><el-checkbox v-model="form.videoPlayback">显示投屏画面</el-checkbox><el-checkbox v-model="form.audioPlayback" :disabled="!form.audio">电脑播放声音</el-checkbox></div>
      <p class="dialog-help">画质和音源沿用当前设备配置。关闭「显示投屏画面」可在后台录制。已打开的投屏会继续运行，同时录屏会增加设备编码负载。</p>
      <p class="form-help">保存目录：{{ directory || '正在读取…' }}<br/>文件自动按设备和时间命名。可在偏好设置中调整保存目录。</p>
      <el-button type="primary" native-type="submit" :loading="saving" :disabled="loading || !directory || !online || !!activeRecording(dialog.serial)">开始录屏</el-button>
    </el-form>
  </el-dialog>
  <el-dialog :model-value="!!log" title="录屏日志" width="760px" @update:model-value="log = null"><pre class="log-output">{{ (workspace.recordings.find(r => r.id === log?.id)?.logs || []).join('\n') || '尚无日志' }}</pre></el-dialog>
</template>
