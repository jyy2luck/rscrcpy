<script setup>
import { computed, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import { Folder, Document, Link, ArrowLeft, ArrowRight } from "@element-plus/icons-vue";
import { ElMessage, ElMessageBox } from "element-plus";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { call, isTauri } from "../lib/api";
import { workspace, run, confirm, reload, launchTransfer } from "../lib/workspace";
const path = ref("/sdcard"); const address = ref(path.value); const entries = ref([]); const selected = ref([]); const search = ref(""); const loading = ref(false); const overwrite = ref(false);
const clipboard = ref(null); const history = ref([path.value]); const historyIndex = ref(0); let epoch = 0; let unlisten;
const editor = reactive({ visible: false, path: "", content: "", original: "", saving: false });
const filtered = computed(() => entries.value.filter(e => e.name.toLowerCase().includes(search.value.toLowerCase())));
const favorites = computed(() => workspace.runtime?.config.favorites[workspace.serial] || []);
const recent = computed(() => workspace.runtime?.config.recentPaths[workspace.serial] || []);
const breadcrumbs = computed(() => path.value.split("/").filter(Boolean).map((name,i,a) => ({ name, path: "/" + a.slice(0,i+1).join("/") })));
const join = (parent, name) => `${parent.replace(/\/$/, "")}/${name}`;
const byteSize = n => n < 1024 ? `${n} B` : n < 1048576 ? `${(n/1024).toFixed(1)} KiB` : `${(n/1048576).toFixed(1)} MiB`;
async function load() {
  const serial = workspace.serial; const currentPath = path.value; const current = ++epoch;
  entries.value = []; selected.value = []; if (!serial) return;
  loading.value = true;
  await run(async () => { const data = await call("list_files", { serial, path: currentPath }); if (current === epoch) entries.value = data; });
  if (current === epoch) loading.value = false;
}
async function navigate(target, addHistory = true) {
  if (!target.startsWith("/")) { ElMessage.warning("请输入设备绝对路径"); return; }
  path.value = target.replace(/\/+$/, "") || "/"; address.value = path.value;
  if (addHistory) { history.value = history.value.slice(0, historyIndex.value + 1); history.value.push(path.value); historyIndex.value++; }
  await load();
  if (workspace.serial && entries.value.length) await run(async () => { await call("save_paths", { serial: workspace.serial, path: path.value, favorite: null }); await reload(); });
}
function goHistory(delta) { historyIndex.value += delta; navigate(history.value[historyIndex.value], false); }
watch(() => workspace.serial, () => { clipboard.value = null; const target = workspace.runtime?.config.recentPaths[workspace.serial]?.[0] || "/sdcard"; history.value = [target]; historyIndex.value = 0; navigate(target, false); }, { immediate: true });
async function askName(title, initial = "") { return (await ElMessageBox.prompt("文件名不能包含 /，也不能是 . 或 ..", title, { inputValue: initial, inputValidator: value => value && ![".",".."].includes(value) && !value.includes("/") && !value.includes("\0") || "请输入有效文件名", confirmButtonText: "确认", cancelButtonText: "取消" })).value; }
function create(directory) { run(async () => { const name = await askName(directory ? "新建目录" : "新建文件"); await call("file_action", { request: { serial: workspace.serial, action: directory ? "mkdir" : "create", paths: [join(path.value, name)], target: null } }); await load(); }); }
function rename(entry) { run(async () => { const name = await askName("重命名", entry.name); await call("file_action", { request: { serial: workspace.serial, action: "rename", paths: [entry.path], target: join(path.value, name) } }); await load(); }); }
function remove(items = selected.value) { run(async () => { if (!items.length) return; await confirm(`永久删除 ${items.length} 项？\n${items.slice(0,5).map(e=>e.name).join("\n")}\n此操作无法撤销。`); await call("file_action", { request: { serial: workspace.serial, action: "delete", paths: items.map(e=>e.path), target: null } }); await load(); }); }
function copy(cut, items = selected.value) { clipboard.value = { serial: workspace.serial, paths: items.map(e=>e.path), cut }; ElMessage.info(cut ? "已剪切，可进入目标目录后粘贴" : "已复制，可进入目标目录后粘贴"); }
function paste() { run(async () => { if (!clipboard.value || clipboard.value.serial !== workspace.serial) return; await call("file_action", { request: { serial: workspace.serial, action: clipboard.value.cut ? "move" : "copy", paths: clipboard.value.paths, target: path.value } }); if (clipboard.value.cut) clipboard.value = null; await load(); }); }
function move(entry) { run(async () => { const { value } = await ElMessageBox.prompt("输入目标目录（绝对路径）", "移动文件", { inputValue: path.value, confirmButtonText: "移动", cancelButtonText: "取消" }); await call("file_action", { request: { serial: workspace.serial, action: "move", paths: [entry.path], target: value } }); await load(); }); }
async function uploadPaths(sources) {
  if (!sources?.length) return;
  if (overwrite.value) await confirm("上传将覆盖设备目标目录中的同名文件，确认继续？");
  await launchTransfer({ serial: workspace.serial, direction: "upload", sources, destination: path.value, overwrite: overwrite.value });
}
function upload(directory) { run(async () => { const paths = await open({ directory, multiple: true }); if (paths) await uploadPaths(Array.isArray(paths) ? paths : [paths]); }); }
function download(items = selected.value) { run(async () => { if (!items.length) return; const destination = await open({ directory: true }); if (!destination) return; if (overwrite.value) await confirm("下载将覆盖本地目标目录中的同名文件，确认继续？"); await launchTransfer({ serial: workspace.serial, direction: "download", sources: items.map(e=>e.path), destination, overwrite: overwrite.value }); }); }
function edit(entry) { run(async () => { const content = await call("read_text", { serial: workspace.serial, path: entry.path }); Object.assign(editor, { visible: true, path: entry.path, content, original: content }); }); }
async function saveText() { editor.saving = true; await run(async () => { await confirm("保存并替换设备上的此文本文件？"); await call("write_text", { serial: workspace.serial, path: editor.path, content: editor.content, expected: editor.original }); editor.visible = false; await load(); }); editor.saving = false; }
function favorite(entry) { run(async () => { await call("save_paths", { serial: workspace.serial, path: entry.path, favorite: !favorites.value.includes(entry.path) }); await reload(); }); }
function entryCommand(command, entry) {
  const actions = { rename, edit, move, favorite, copy: e => copy(false, [e]), cut: e => copy(true, [e]), remove: e => remove([e]) };
  actions[command](entry);
}
function preview(entry) { if (entry.kind === "directory") navigate(entry.path); else run(() => call("preview_file", { serial: workspace.serial, path: entry.path })); }
function onCompleted() { if (workspace.tab === "files") load(); }
onMounted(async () => {
  window.addEventListener("transfer-completed", onCompleted);
  if (isTauri()) unlisten = await getCurrentWebview().onDragDropEvent(event => { if (event.payload.type === "drop" && workspace.tab === "files" && workspace.serial) run(() => uploadPaths(event.payload.paths)); });
});
onUnmounted(() => { unlisten?.(); window.removeEventListener("transfer-completed", onCompleted); });
</script>

<template>
  <section class="device-panel file-browser">
    <div class="file-address"><el-button :disabled="historyIndex === 0" @click="goHistory(-1)" aria-label="后退" :icon="ArrowLeft"></el-button><el-button :disabled="historyIndex >= history.length - 1" @click="goHistory(1)" aria-label="前进" :icon="ArrowRight"></el-button><el-button :disabled="path === '/'" @click="navigate(path.substring(0, path.lastIndexOf('/')) || '/')">上级</el-button><el-input v-model="address" aria-label="设备目录" @keyup.enter="navigate(address)"/><el-button :loading="loading" :disabled="!workspace.serial" @click="navigate(address)">打开</el-button><el-dropdown trigger="click" @command="navigate"><el-button>收藏／最近</el-button><template #dropdown><el-dropdown-menu><el-dropdown-item disabled>收藏</el-dropdown-item><el-dropdown-item v-for="p in favorites" :key="p" :command="p">{{ p }}</el-dropdown-item><el-dropdown-item disabled>最近访问</el-dropdown-item><el-dropdown-item v-for="p in recent" :key="p" :command="p">{{ p }}</el-dropdown-item></el-dropdown-menu></template></el-dropdown></div>
    <div class="file-breadcrumbs"><button class="text-button" @click="navigate('/')">根目录</button><template v-for="item in breadcrumbs" :key="item.path"><span>/</span><button class="text-button" @click="navigate(item.path)">{{ item.name }}</button></template><el-button text size="small" @click="favorite({ path })">{{ favorites.includes(path) ? '取消目录收藏' : '收藏此目录' }}</el-button></div>
    <div class="file-toolbar"><el-button size="small" :disabled="!workspace.serial" @click="create(true)">新建目录</el-button><el-button size="small" :disabled="!workspace.serial" @click="create(false)">新建文件</el-button><el-dropdown :disabled="!workspace.serial" @command="command => upload(command === 'directory')"><el-button size="small" :disabled="!workspace.serial">上传 ▾</el-button><template #dropdown><el-dropdown-menu><el-dropdown-item command="file">选择文件</el-dropdown-item><el-dropdown-item command="directory">选择目录</el-dropdown-item></el-dropdown-menu></template></el-dropdown><el-button size="small" :disabled="!selected.length" @click="download()">下载</el-button><el-button size="small" :disabled="!selected.length" @click="copy(false)">复制</el-button><el-button size="small" :disabled="!selected.length" @click="copy(true)">剪切</el-button><el-button size="small" :disabled="!clipboard || !workspace.serial" @click="paste">粘贴</el-button><el-button size="small" type="danger" :disabled="!selected.length" @click="remove()">删除</el-button><el-checkbox v-model="overwrite">传输时允许覆盖</el-checkbox><el-input v-model="search" clearable placeholder="筛选当前目录" aria-label="筛选文件"/></div>
    <el-table :data="filtered" row-key="path" v-loading="loading" @selection-change="selected = $event" @row-dblclick="preview" empty-text="目录为空或尚未连接设备"><el-table-column type="selection" width="40"/><el-table-column prop="name" label="名称" sortable min-width="220"><template #default="{ row }"><button class="text-button filename" @click="preview(row)"><el-icon><component :is="row.kind === 'directory' ? Folder : row.kind === 'link' ? Link : Document"/></el-icon><span>{{ row.name }}</span></button></template></el-table-column><el-table-column prop="size" label="大小" sortable width="110"><template #default="{ row }">{{ row.kind === 'directory' ? '—' : byteSize(row.size) }}</template></el-table-column><el-table-column prop="modified" label="修改时间" sortable min-width="170"><template #default="{ row }">{{ new Date(row.modified * 1000).toLocaleString() }}</template></el-table-column><el-table-column label="操作" width="180"><template #default="{ row }"><el-button size="small" text @click="download([row])">下载</el-button><el-dropdown trigger="click" @command="command => entryCommand(command, row)"><el-button size="small" text>更多 ▾</el-button><template #dropdown><el-dropdown-menu><el-dropdown-item command="rename">重命名</el-dropdown-item><el-dropdown-item v-if="row.kind === 'file'" command="edit">编辑文本</el-dropdown-item><el-dropdown-item command="move">移动</el-dropdown-item><el-dropdown-item command="copy">复制</el-dropdown-item><el-dropdown-item command="cut">剪切</el-dropdown-item><el-dropdown-item command="favorite">{{ favorites.includes(row.path) ? '取消收藏' : '收藏' }}</el-dropdown-item><el-dropdown-item command="remove">删除</el-dropdown-item></el-dropdown-menu></template></el-dropdown></template></el-table-column></el-table>
    <p class="file-hint">支持拖入本地文件或目录上传。设备复制／移动遇到同名项会停止，已完成的项会保留。</p>
  </section>
  <el-dialog v-model="editor.visible" :title="`编辑 ${editor.path}`" width="850px" :close-on-click-modal="false"><el-input v-model="editor.content" type="textarea" :rows="20" class="text-editor" aria-label="文件内容"/><template #footer><el-button @click="editor.visible = false">取消</el-button><el-button type="primary" :loading="editor.saving" @click="saveText">保存到设备</el-button></template></el-dialog>
</template>
