<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { Check, Copy, Pause, Play, Search, Trash2 } from "@lucide/vue";
import ConfirmAction from "@/components/ConfirmAction.vue";
import { levels, type LogEntry, type LogLevel } from "@/lib/activity";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const route = useRoute();
const router = useRouter();
const level = ref<LogLevel | "all">("all");
const search = ref("");
const paused = ref<LogEntry[]>();
const confirm = ref<InstanceType<typeof ConfirmAction>>();
const copied = ref<number>();
const failed = ref(false);
let feedback: number;
onUnmounted(() => window.clearTimeout(feedback));

watch(() => route.query.target, target => {
  if (typeof target === "string") search.value = target;
}, { immediate: true });

function changeSearch(value: string) {
  search.value = value;
  if (route.query.target) void router.replace({ name: "logs" });
}

const visible = computed(() => {
  const term = search.value.trim().toLowerCase();
  return (paused.value ?? client.logs).filter(item => {
    if (level.value !== "all" && item.level !== level.value) return false;
    if (route.query.target && term === route.query.target) return item.message.split(" ").includes(term);
    return [item.time, item.source, item.message, item.level, levels[item.level]]
      .some(text => text.toLowerCase().includes(term));
  });
});

function clearLogs() {
  client.clearLogs();
  paused.value = undefined;
}

async function copy(item: LogEntry) {
  failed.value = false;
  try {
    const text = [item.time, item.level, item.source, item.message].join(" ");
    if (navigator.clipboard) {
      await navigator.clipboard.writeText(text);
    } else {
      // The HTTP development origin may not expose the Clipboard API.
      const field = document.createElement("textarea");
      const previous = document.activeElement;
      field.style.cssText = "position:fixed;left:-9999px;top:0";
      field.value = text;
      document.body.append(field);
      try {
        field.select();
        failed.value = !document.execCommand("copy");
      } finally {
        field.remove();
        if (previous instanceof HTMLElement) previous.focus({ preventScroll: true });
      }
    }
    if (!failed.value) copied.value = item.id;
  } catch {
    failed.value = true;
  }
  window.clearTimeout(feedback);
  feedback = window.setTimeout(() => { copied.value = undefined; failed.value = false; }, 2200);
}
</script>

<template>
  <section class="activity-view" aria-label="运行日志">
    <div class="list-toolbar">
      <div class="segment" role="group" aria-label="日志级别">
        <button :aria-pressed="level === 'all'" @click="level = 'all'">全部</button>
        <button v-for="(label, key) in levels" :key="key" :aria-pressed="level === key"
          @click="level = key">{{ label }}</button>
      </div>
      <label class="list-search">
        <Search :size="15" />
        <input type="search" aria-label="搜索日志" placeholder="搜索日志或来源" :value="search"
          @input="changeSearch(($event.target as HTMLInputElement).value)" />
      </label>
      <div class="flex gap-2">
        <button class="icon-btn log-action" :aria-pressed="!!paused" :title="paused ? '继续显示' : '暂停显示'"
          :aria-label="paused ? '继续显示' : '暂停显示'" @click="paused = paused ? undefined : client.logs.slice()">
          <Play v-if="paused" :size="16" /><Pause v-else :size="16" />
        </button>
        <button class="icon-btn log-action" title="清空日志" aria-label="清空日志"
          :disabled="!client.logs.length" @click="confirm?.open()"><Trash2 :size="16" /></button>
      </div>
    </div>
    <p v-if="paused" role="status" class="mb-3 text-xs text-muted-foreground">已暂停显示，恢复后可查看新日志。</p>
    <p v-if="failed" role="alert" class="mb-3 text-xs text-destructive">无法访问剪贴板，请选中文本后手动复制。</p>
    <div class="data-list">
      <table class="activity-table log-table">
        <thead class="list-heading">
          <tr>
            <th>时间</th><th>级别</th><th>来源</th><th>内容 · {{ visible.length }}</th>
            <th class="action-cell"><span class="sr-only">复制</span></th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in visible" :key="item.id">
            <td><time>{{ item.time }}</time></td>
            <td><span class="log-level" :class="item.level">{{ levels[item.level] }}</span></td>
            <td>{{ item.source }}</td>
            <td>{{ item.message }}</td>
            <td class="action-cell">
              <button class="icon-btn" title="复制日志" aria-label="复制日志" @click="copy(item)">
                <Check v-if="copied === item.id" :size="15" /><Copy v-else :size="14" />
              </button>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="!visible.length" class="empty-list">
        {{ (paused ?? client.logs).length ? "没有匹配的日志" : "暂无日志" }}
        <button v-if="level !== 'all' || search" class="ml-2 text-primary underline"
          @click="level = 'all'; changeSearch('')">清除筛选</button>
      </p>
    </div>
    <ConfirmAction ref="confirm" title="清空日志？" action="确认清空" @confirm="clearLogs">
      将清空本次会话的全部 {{ client.logs.length }} 条日志，包括筛选后隐藏的记录。
    </ConfirmAction>
  </section>
</template>
