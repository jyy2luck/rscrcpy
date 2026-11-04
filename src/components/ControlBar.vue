<script setup>
import { computed, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { call } from "../lib/api";
import { workspace, run, confirm, reload, openTool, launchTransfer, activeRecording, toggleRecording } from "../lib/workspace";
const props = defineProps({ serial: { type: String, required: true }, disabled: Boolean, floating: Boolean });
const actions = {
  back: "返回", home: "主页", recent: "最近任务", notification: "通知栏", power: "电源", screenOff: "熄屏",
  rotatePortrait: "竖屏", rotateLandscape: "横屏", volumeUp: "音量＋", volumeDown: "音量－", mute: "静音",
  screenshot: "截图", record: "录屏", apps: "应用", install: "安装 APK", files: "文件", terminal: "终端", reboot: "重启设备",
};
const order = computed(() => [...new Set([...(workspace.runtime?.config.controlOrder || []), ...Object.keys(actions)])].filter(id => actions[id]));
const busy = ref("");
const dragged = ref("");
async function trigger(id) {
  busy.value = id;
  await run(async () => {
    if (["apps", "files", "terminal"].includes(id)) return openTool(id, props.serial);
    if (id === "reboot") await confirm("确定重启这台 Android 设备？正在进行的任务会中断。");
    if (id === "screenshot") return call("screenshot_clipboard", { serial: props.serial });
    if (id === "record") return toggleRecording(props.serial);
    if (id === "install") {
      const files = await open({ multiple: true, filters: [{ name: "Android 安装包", extensions: ["apk"] }] });
      if (files?.length) await launchTransfer({ serial: props.serial, direction: "install", sources: files, destination: "", overwrite: false });
      return;
    }
    await call("control_device", { serial: props.serial, action: id });
  });
  busy.value = "";
}
function drop(target) {
  const ids = [...order.value];
  if (!dragged.value || target === dragged.value) return;
  ids.splice(ids.indexOf(dragged.value), 1); ids.splice(ids.indexOf(target), 0, dragged.value);
  dragged.value = "";
  run(async () => { await call("save_control_order", { order: ids }); await reload(); });
}
</script>

<template>
  <div class="control-bar" :class="{ floating }" aria-label="设备控制栏">
    <el-button v-for="id in order" :key="id" size="small" :type="id === 'reboot' || id === 'record' && activeRecording(serial) ? 'danger' : 'default'" :disabled="(disabled && !(id === 'record' && activeRecording(serial))) || !!busy || id === 'record' && (!!workspace.recordingBusy[serial] || activeRecording(serial)?.status === 'stopping')" :loading="busy === id || id === 'record' && !!workspace.recordingBusy[serial]" :draggable="!floating" :title="floating ? actions[id] : `${actions[id]} · 可拖拽排序`" @dragstart="dragged = id" @dragover.prevent @drop.prevent="drop(id)" @click="trigger(id)">{{ id === 'record' && activeRecording(serial) ? activeRecording(serial).status === 'stopping' ? '正在保存…' : '停止录屏' : actions[id] }}</el-button>
  </div>
</template>
