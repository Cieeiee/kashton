<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  ArrowDown, ArrowUp, ChevronDown, ChevronUp, Cloud, Code2, Folder, Globe2,
  ListFilter, Network, Search, Unplug, Video, X,
} from "@lucide/vue";
import { Button } from "@/components/ui/button";
import ConfirmAction from "@/components/ConfirmAction.vue";
import { duration, formatRate, speedUnit } from "@/lib/activity";
import { formatTime } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const protocols = ["全部", "TCP", "UDP"];
const protocol = ref("全部");
const search = ref("");
const sort = ref<"down" | "up" | "startedAt">();
const descending = ref(true);
const details = ref<HTMLDialogElement>();
const selectedId = ref<string>();
const selected = computed(() => client.connections.find(item => item.id === selectedId.value));
watch(selected, value => { if (!value) details.value?.close(); });
const batch = ref<string[]>([]);
const confirm = ref<InstanceType<typeof ConfirmAction>>();
const icons: Record<string, typeof Globe2> = {
  云盘同步: Cloud, 视频会议: Video, 文件共享: Folder, 代码编辑器: Code2, 系统服务: Network,
};
const columns = [
  { key: "down", label: "下载", icon: ArrowDown },
  { key: "up", label: "上传", icon: ArrowUp },
  { key: "startedAt", label: "时长", icon: null },
] as const;

const filtered = computed(() => {
  const term = search.value.trim().toLowerCase();
  const rows = client.connections.filter(item =>
    (protocol.value === "全部" || item.protocol === protocol.value) &&
    [item.host + ":" + item.port, item.process, item.outbound, item.source, item.rule, item.protocol]
      .some(text => text.toLowerCase().includes(term)));
  const key = sort.value;
  if (key) {
    const direction = (descending.value ? -1 : 1) * (key === "startedAt" ? -1 : 1);
    rows.sort((a, b) => (a[key] - b[key]) * direction);
  }
  return rows;
});

function sortBy(key: typeof columns[number]["key"]) {
  if (sort.value !== key) {
    sort.value = key;
    descending.value = true;
  } else if (descending.value) descending.value = false;
  else sort.value = undefined;
}

function inspect(id: string) {
  selectedId.value = id;
  details.value?.showModal();
}

function disconnect(ids: string[]) {
  details.value?.close();
  client.disconnect(ids);
}

function resetFilters() {
  protocol.value = "全部";
  search.value = "";
}
</script>

<template>
  <section class="activity-view" aria-label="连接管理">
    <div class="list-toolbar">
      <div class="segment" role="group" aria-label="协议筛选">
        <button v-for="type in protocols" :key="type" :aria-pressed="protocol === type"
          @click="protocol = type">{{ type }}</button>
      </div>
      <label class="list-search">
        <Search :size="15" />
        <input v-model="search" type="search" aria-label="搜索连接" placeholder="目标、进程或节点" />
      </label>
      <Button size="sm" variant="outline" class="batch-action" :disabled="!filtered.length"
        @click="batch = filtered.map(item => item.id); confirm?.open()">
        <Unplug />{{ filtered.length === client.connections.length ? "断开全部" : "断开匹配项" }}
      </Button>
    </div>

    <div class="data-list">
      <table class="activity-table connection-table">
        <thead class="list-heading">
          <tr>
            <th>目标 · {{ filtered.length }}</th>
            <th>出站</th>
            <th v-for="col in columns" :key="col.key" :class="'col-' + col.key"
              :aria-sort="sort === col.key ? (descending ? 'descending' : 'ascending') : 'none'">
              <button @click="sortBy(col.key)">
                <component v-if="col.icon" :is="col.icon" :class="col.key" :size="13" />
                {{ col.label }}
                <component v-if="sort === col.key" :is="descending ? ChevronDown : ChevronUp" :size="12" />
              </button>
            </th>
            <th class="action-cell"><span class="sr-only">断开连接</span></th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in filtered" :key="item.id" @click="inspect(item.id)">
            <td>
              <button class="endpoint" aria-haspopup="dialog">
                <span class="process-icon"><component :is="icons[item.process] ?? Globe2" :size="16" /></span>
                <span class="min-w-0">
                  <span class="cell-main">{{ item.host }}</span>
                  <span class="cell-sub">{{ item.process }} · {{ item.protocol }}</span>
                </span>
              </button>
            </td>
            <td>
              <span class="cell-main">{{ item.outbound }}</span>
              <span class="cell-sub">{{ item.rule }}</span>
            </td>
            <td class="col-down"><span class="cell-rate">{{ formatRate(item.down) }}</span> {{ speedUnit }}</td>
            <td class="col-up"><span class="cell-rate">{{ formatRate(item.up) }}</span> {{ speedUnit }}</td>
            <td class="col-startedAt">{{ duration(Math.max(0, client.now - item.startedAt)) }}</td>
            <td class="action-cell">
              <button type="button" class="icon-btn" :aria-label="'断开 ' + item.host" title="断开连接"
                @click.stop="disconnect([item.id])"><X :size="15" /></button>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="!filtered.length" class="empty-list">
        <template v-if="!client.running">{{ client.desktop ? "内核已停止" : "演示已停止" }}</template>
        <template v-else-if="!client.connections.length">
          暂无活跃连接
          <button v-if="!client.desktop" class="ml-2 text-primary underline" @click="resetFilters(); client.reconnect()">重新模拟连接</button>
        </template>
        <template v-else>
          没有匹配的连接
          <button class="ml-2 text-primary underline" @click="resetFilters">清除筛选</button>
        </template>
      </p>
    </div>

    <dialog ref="details" class="panel activity-dialog" aria-label="连接详情" @close="selectedId = undefined">
      <template v-if="selected">
        <div class="panel-heading">
          <h2>连接详情</h2>
          <button class="icon-btn" aria-label="关闭详情" @click="details?.close()"><X :size="17" /></button>
        </div>
        <dl class="connection-details">
          <dt>目标</dt><dd>{{ selected.host }}:{{ selected.port }}</dd>
          <dt>来源</dt><dd>{{ selected.source }}</dd>
          <dt>进程 / 协议</dt><dd>{{ selected.process }} · {{ selected.protocol }}</dd>
          <dt>出站 / 规则</dt><dd>{{ selected.outbound }} · {{ selected.rule }}</dd>
          <dt>下载 / 上传</dt>
          <dd>{{ formatRate(selected.down) }} / {{ formatRate(selected.up) }} {{ speedUnit }}</dd>
          <dt>建立时间</dt><dd>{{ formatTime(selected.startedAt) }} · {{ duration(Math.max(0, client.now - selected.startedAt)) }}</dd>
        </dl>
        <div class="flex items-center justify-between">
          <RouterLink :to="{ name: 'logs', query: { target: selected.host + ':' + selected.port } }"
            class="flex items-center gap-2 text-primary"><ListFilter :size="15" />查看相关日志</RouterLink>
          <Button size="sm" variant="outline" @click="disconnect([selected.id])">断开连接</Button>
        </div>
      </template>
    </dialog>

    <ConfirmAction ref="confirm" title="断开连接？" action="确认断开"
      @confirm="disconnect(batch)">
      将断开当前列表中的 {{ batch.length }} 条{{ client.desktop ? "" : "演示" }}连接。未显示的连接不受影响。
    </ConfirmAction>
  </section>
</template>
