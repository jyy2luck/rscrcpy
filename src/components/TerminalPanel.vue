<script setup>
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { Channel } from "@tauri-apps/api/core";
import "@xterm/xterm/css/xterm.css";
import { call } from "../lib/api";
import { darkTheme } from "../lib/theme";
import { workspace, run, confirm } from "../lib/workspace";
const sessions = ref([]); const active = ref(""); const containers = new Map(); const terminals = new Map();
let sequence = 0;
const terminalTheme = () => darkTheme.value ? { background: "#202a31", foreground: "#e9eef1", cursor: "#f0ac8b", selectionBackground: "#53636f" } : { background: "#ffffff", foreground: "#20272b", cursor: "#a8401f", selectionBackground: "#ead1c5" };
watch(darkTheme, () => { for (const { terminal } of terminals.values()) terminal.options.theme = terminalTheme(); });
async function requestClose(key) { const session = sessions.value.find(s => s.key === key); await run(async () => { if (session?.id && !session.exited) await confirm("关闭此标签会结束对应的终端进程。切换工具页面会保留会话。", "关闭终端会话？"); close(key); }); }
async function openTerminal(local) {
  const key = String(++sequence); const serial = local ? null : workspace.serial;
  if (!local && !serial) return;
  sessions.value.push({ key, title: local ? "本机终端" : `设备 ${serial}`, id: "", exited: false }); active.value = key;
  await nextTick();
  const terminal = new Terminal({ cursorBlink: true, fontSize: 14, scrollback: 5000, theme: terminalTheme(), allowProposedApi: false });
  const fit = new FitAddon(); terminal.loadAddon(fit); terminal.open(containers.get(key)); fit.fit();
  const output = new Channel();
  output.onmessage = event => { if (!terminals.has(key)) return; if (event.type === "data") terminal.write(new Uint8Array(event.bytes)); else { terminal.writeln(`\r\n[终端已退出：${event.code ?? event.message}]`); const session = sessions.value.find(s => s.key === key); if (session) session.exited = true; } };
  const observer = new ResizeObserver(() => { if (containers.get(key)?.offsetWidth) { fit.fit(); const session = sessions.value.find(s => s.key === key); if (session?.id && !session.exited) run(() => call("resize_terminal", { id: session.id, columns: terminal.cols, rows: terminal.rows })); } }); observer.observe(containers.get(key));
  let inputQueue = Promise.resolve();
  const input = terminal.onData(data => { const session = sessions.value.find(s => s.key === key); if (session?.id && !session.exited) inputQueue = inputQueue.then(() => run(() => call("write_terminal", { id: session.id, data }))); });
  terminals.set(key, { terminal, observer, input });
  await run(async () => {
    const id = await call("open_terminal", { serial, columns: terminal.cols, rows: terminal.rows, output });
    const session = sessions.value.find(s => s.key === key);
    if (session) session.id = id; else await call("close_terminal", { id });
  });
  if (!sessions.value.find(s => s.key === key)?.id) { const session = sessions.value.find(s=>s.key===key); if (session) session.exited = true; }
  terminal.focus();
}
function close(key) {
  const session = sessions.value.find(s => s.key === key);
  if (session?.id) run(() => call("close_terminal", { id: session.id }));
  const state = terminals.get(key); state?.observer.disconnect(); state?.input.dispose(); state?.terminal.dispose(); terminals.delete(key); containers.delete(key);
  sessions.value = sessions.value.filter(s => s.key !== key); if (active.value === key) active.value = sessions.value.at(-1)?.key || "";
}
function setContainer(key, element) { if (element) containers.set(key, element); }
onBeforeUnmount(() => { for (const session of [...sessions.value]) close(session.key); });
</script>
<template>
  <section class="device-panel terminal-panel"><div class="panel-toolbar"><div><h2>交互式终端</h2><p class="form-help">支持 Ctrl-C、方向键和窗口缩放；切换工具会保留会话。</p></div><div class="toolbar-actions"><el-button :disabled="!workspace.serial || sessions.length >= 12" @click="openTerminal(false)">新建设备终端</el-button><el-button :disabled="sessions.length >= 12" @click="openTerminal(true)">新建本机终端</el-button></div></div><el-tabs v-if="sessions.length" v-model="active" type="card" closable @tab-remove="requestClose"><el-tab-pane v-for="session in sessions" :key="session.key" :name="session.key" :label="`${session.title}${session.exited ? ' · 已退出' : ''}`"><div :ref="element => setContainer(session.key, element)" class="terminal-surface"/></el-tab-pane></el-tabs><el-empty v-else description="创建终端后即可输入命令。切换页面会保留会话，关闭标签会结束对应进程。"/></section>
</template>
