<script setup>
import { call } from "../lib/api";
import { workspace, run, toggleRecording } from "../lib/workspace";
const labels = { scanning: "扫描中", running: "执行中", completed: "已完成", cancelled: "已取消", error: "失败", starting: "正在启动", recording: "正在录屏", stopping: "正在保存" };
</script>
<template>
  <section class="task-list">
    <div v-if="workspace.recordings.length" class="section-heading"><h2>录屏</h2></div>
    <article v-for="recording in workspace.recordings" :key="recording.id" class="task-row">
      <div class="task-info"><strong>{{ labels[recording.status] }} · {{ recording.serial }}</strong><span>{{ recording.path || '等待输出文件' }}</span><span v-if="recording.status === 'stopping'">正在完成文件写入，请等待“已保存”提示。</span><small v-if="recording.error" class="error-text">{{ recording.error }}</small></div>
      <el-button v-if="['starting','recording'].includes(recording.status)" :loading="!!workspace.recordingBusy[recording.serial]" @click="run(() => toggleRecording(recording.serial))">停止录屏</el-button>
      <el-button v-else-if="recording.status === 'completed'" @click="run(() => call('open_recording', { id: recording.id, reveal: true }))">定位文件</el-button>
    </article>
    <div v-if="workspace.tasks.length" class="section-heading inline-heading"><h2>文件与安装</h2><el-button text @click="workspace.tasks = workspace.tasks.filter(t => ['scanning','running'].includes(t.status))">清除已结束</el-button></div>
    <article v-for="task in workspace.tasks" :key="task.id" class="task-row">
      <div class="task-info"><strong>{{ labels[task.status] }} · {{ task.filesDone }}/{{ task.filesTotal }} 项</strong><span :title="task.file">{{ task.file || '正在扫描文件…' }}</span><small v-if="task.error" class="error-text">{{ task.error }}</small></div>
      <el-progress :percentage="task.total ? Math.min(100, Math.round(task.done / task.total * 100)) : task.status === 'completed' ? 100 : 0" :status="task.status === 'error' ? 'exception' : task.status === 'completed' ? 'success' : ''"/>
      <el-button v-if="['scanning','running'].includes(task.status)" @click="run(() => call('cancel_transfer', { id: task.id }))">取消</el-button>
    </article>
    <div v-if="!workspace.tasks.length && !workspace.recordings.length" class="task-empty"><h2>还没有任务</h2><p>录屏、文件传输和 APK 安装进度会显示在这里。</p></div>
  </section>
</template>
