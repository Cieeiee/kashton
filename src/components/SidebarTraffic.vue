<script setup lang="ts">
import { computed, ref } from "vue";
import { Activity, ArrowDown, ArrowUp, Waypoints, Cpu, Expand, X } from "@lucide/vue";
import { formatRate, speedUnit } from "@/lib/activity";
import { formatTime } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const dialog = ref<HTMLDialogElement>();
const expanded = ref(false);
const minutes = ref(1);
const cursor = ref<number>();

function samples(step: number) {
  return Array.from({ length: 61 }, (_, i) => {
    const time = client.now - (60 - i) * step;
    return { time, ...client.trafficAt(time) };
  });
}

const recent = computed(() => samples(1));
const series = computed(() => minutes.value === 1 ? recent.value : samples(minutes.value));
const ceiling = computed(() => {
  const peak = Math.max(...recent.value.map(p => Math.max(p.down, p.up)), ...series.value.map(p => Math.max(p.down, p.up)));
  return client.desktop ? Math.max(1, 2 ** Math.ceil(Math.log2(peak))) : 32;
});
const speed = computed(() => recent.value[60]);
const stats = computed(() => {
  const { down, up } = speed.value;
  return [
    { title: "下载速度", icon: ArrowDown, value: formatRate(down), unit: speedUnit, color: "down" },
    { title: "上传速度", icon: ArrowUp, value: formatRate(up), unit: speedUnit, color: "up" },
    { title: "活跃连接", icon: Waypoints, value: client.connections.length, unit: "", color: "connections" },
    { title: "内存占用", icon: Cpu, value: client.memory, unit: "MB", color: "memory" },
  ];
});

const lines = ["down", "up"] as const;
// Use a shared tangent at each sample. Flatten local extrema to avoid overshooting.
function curve(data: typeof recent.value, key: typeof lines[number]) {
  const y = data.map(point => 160 - point[key] * 160 / ceiling.value);
  const slopes = y.map((value, i) => {
    const left = value - y[i - 1];
    const right = y[i + 1] - value;
    return left * right > 0 ? 2 * left * right / (left + right) : 0;
  });
  let path = "M0 " + y[0];
  for (let i = 1; i < y.length; i++) {
    const x = i * 10;
    path += ` C${x - 6.67} ${y[i - 1] + slopes[i - 1] / 3} ${x - 3.33} ${y[i] - slopes[i] / 3} ${x} ${y[i]}`;
  }
  return path;
}
const miniPaths = computed(() => lines.map(key => curve(recent.value, key)));
const paths = computed(() => minutes.value === 1 ? miniPaths.value : lines.map(key => curve(series.value, key)));

function openDetails() {
  expanded.value = true;
  dialog.value?.showModal();
}

function closeDetails() {
  expanded.value = false;
  cursor.value = undefined;
}

function inspect(event: PointerEvent) {
  const area = (event.currentTarget as HTMLElement).getBoundingClientRect();
  cursor.value = Math.max(0, Math.min(60, Math.round((event.clientX - area.left) * 60 / area.width)));
}
const point = computed(() => series.value[cursor.value ?? 60]);
</script>

<template>
  <button type="button" class="traffic-preview" aria-label="查看流量监控" title="查看流量监控"
    aria-haspopup="dialog" @click="openDetails">
    <span class="traffic-title"><Activity :size="16" />流量监控<Expand :size="13" class="ml-auto" /></span>
    <svg viewBox="0 0 600 160" preserveAspectRatio="none" class="sparkline" aria-hidden="true">
      <g v-for="(key, i) in lines" :key="key" :class="key">
        <path :d="miniPaths[i] + ' L600 160 H0 Z'" fill="currentColor" fill-opacity=".1" />
        <path :d="miniPaths[i]" fill="none" stroke="currentColor" stroke-width="1.4" vector-effect="non-scaling-stroke" />
      </g>
    </svg>
    <span class="rates">
      <span><ArrowDown :size="13" class="down" />{{ formatRate(speed.down) }}</span>
      <span><ArrowUp :size="13" class="up" />{{ formatRate(speed.up) }}</span>
      <small>{{ speedUnit }}</small>
    </span>
  </button>

  <Teleport to="body">
    <dialog ref="dialog" aria-label="流量监控" class="traffic-dialog" @close="closeDetails">
      <section v-if="expanded" class="panel traffic">
        <div class="panel-heading">
          <h2><Activity />流量监控</h2>
          <div class="segment ml-auto" role="group" aria-label="流量时间范围">
            <button v-for="range in [1, 5, 15]" :key="range" :aria-pressed="minutes === range"
              @click="minutes = range">{{ range }} 分钟</button>
          </div>
          <button class="icon-btn" aria-label="关闭流量监控" @click="dialog?.close()"><X :size="17" /></button>
        </div>
        <div class="stats">
          <div v-for="item in stats" :key="item.title" class="metric">
            <div class="metric-title">
              <span class="metric-icon" :class="item.color"><component :is="item.icon" :size="16" /></span>
              {{ item.title }}
            </div>
            <div class="reading">{{ item.value }} <span>{{ item.unit }}</span></div>
          </div>
        </div>
        <div class="plot" role="img" :aria-label="`最近 ${minutes} 分钟的下载和上传速度，单位 ${speedUnit}`"
          @pointermove="inspect" @pointerleave="cursor = undefined" @pointercancel="cursor = undefined">
          <div v-for="(tick, i) in [4, 3, 2, 1, 0]" :key="tick" class="grid-line" :style="{ top: i * 25 + '%' }">
            <span>{{ tick * ceiling / 4 }}</span>
          </div>
          <svg viewBox="0 0 600 160" preserveAspectRatio="none" class="curves">
            <g v-for="(key, i) in lines" :key="key" :class="key">
              <defs>
                <linearGradient :id="key" x1="0" x2="0" y1="0" y2="1">
                  <stop offset="0%" stop-color="currentColor" stop-opacity=".18" />
                  <stop offset="100%" stop-color="currentColor" stop-opacity=".015" />
                </linearGradient>
              </defs>
              <path :d="paths[i] + ' L600 160 H0 Z'" :fill="`url(#${key})`" />
              <path :d="paths[i]" fill="none" stroke="currentColor" stroke-width="1.8" vector-effect="non-scaling-stroke" />
            </g>
          </svg>
          <div class="x-axis">
            <span v-for="i in [0, 10, 20, 30, 40, 50, 60]" :key="i">{{ formatTime(series[i].time) }}</span>
          </div>
          <div class="probe" :style="{ left: (cursor ?? 60) / 60 * 100 + '%' }">
            <i v-for="key in lines" :key="key" :class="key" :style="{ bottom: point[key] / ceiling * 100 + '%' }" />
            <div v-if="cursor !== undefined" class="guide">
              <div class="tooltip" :class="{ flip: cursor > 30 }">
                <strong>{{ formatTime(point.time) }}</strong>
                <div class="down">下载 {{ formatRate(point.down) }} {{ speedUnit }}</div>
                <div class="up">上传 {{ formatRate(point.up) }} {{ speedUnit }}</div>
              </div>
            </div>
          </div>
        </div>
      </section>
    </dialog>
  </Teleport>
</template>
