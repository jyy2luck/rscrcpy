<script setup>
import { call } from "../lib/api";
import { workspace, run } from "../lib/workspace";
const labels = { scanning: "扫描中", running: "执行中", completed: "已完成", cancelled: "已取消", error: "失败" };
</script>
<template>
  <section v-if="workspace.tasks.length" class="task-list settings-card">
    <div class="section-heading inline-heading"><h2>任务</h2><el-button text @click="workspace.tasks = workspace.tasks.filter(t => ['scanning','running'].includes(t.status))">清除已结束</el-button></div>
    <article v-for="task in workspace.tasks" :key="task.id" class="task-row">
      <div class="task-info"><strong>{{ labels[task.status] }} · {{ task.filesDone }}/{{ task.filesTotal }} 项</strong><span :title="task.file">{{ task.file || '正在扫描文件…' }}</span><small v-if="task.error" class="error-text">{{ task.error }}</small></div>
      <el-progress :percentage="task.total ? Math.min(100, Math.round(task.done / task.total * 100)) : task.status === 'completed' ? 100 : 0" :status="task.status === 'error' ? 'exception' : task.status === 'completed' ? 'success' : ''" />
      <el-button v-if="['scanning','running'].includes(task.status)" size="small" @click="run(() => call('cancel_transfer', { id: task.id }))">取消</el-button>
    </article>
  </section>
</template>
