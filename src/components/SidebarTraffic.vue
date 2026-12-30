<script setup lang="ts">
import { Badge } from "@/components/ui/badge";
import {
  Dialog,
  DialogDescription,
  DialogHeader,
  DialogContent,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import { Field, FieldDescription, FieldTitle } from "@/components/ui/field";
import { SidebarMenuButton } from "@/components/ui/sidebar";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { computed, ref } from "vue";
import { Activity, ArrowDown, ArrowUp, Waypoints, Cpu, Expand } from "@lucide/vue";
import { formatRate, speedUnit } from "@/lib/activity";
import { formatTime } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const colors = { down: "var(--chart-1)", up: "var(--chart-2)" };
const minutes = ref(1);
const cursor = ref<number>();

function samples(step: number) {
  return Array.from({ length: 61 }, (_, i) => {
    const time = client.now - (60 - i) * step;
    return { time, ...client.trafficAt(time) };
  });
}

const recent = computed(() => samples(1));
const series = computed(() => (minutes.value === 1 ? recent.value : samples(minutes.value)));
const ceiling = computed(() => {
  const peak = Math.max(...recent.value.map((p) => Math.max(p.down, p.up)), ...series.value.map((p) => Math.max(p.down, p.up)));
  return client.desktop ? Math.max(1, 2 ** Math.ceil(Math.log2(peak))) : 32;
});
const speed = computed(() => recent.value[60]);
const stats = computed(() => {
  const { down, up } = speed.value;
  return [
    { title: "Download", icon: ArrowDown, value: formatRate(down), unit: speedUnit },
    { title: "Upload", icon: ArrowUp, value: formatRate(up), unit: speedUnit },
    { title: "Active connections", icon: Waypoints, value: client.connections.length, unit: "" },
    { title: "Memory", icon: Cpu, value: client.memory, unit: "MB" },
  ];
});

const lines = ["down", "up"] as const;
// Use a shared tangent at each sample. Flatten local extrema to avoid overshooting.
function curve(data: typeof recent.value, key: (typeof lines)[number]) {
  const y = data.map((point) => 160 - (point[key] * 160) / ceiling.value);
  const slopes = y.map((value, i) => {
    const left = value - y[i - 1];
    const right = y[i + 1] - value;
    return left * right > 0 ? (2 * left * right) / (left + right) : 0;
  });
  let path = "M0 " + y[0];
  for (let i = 1; i < y.length; i++) {
    const x = i * 10;
    path += ` C${x - 6.67} ${y[i - 1] + slopes[i - 1] / 3} ${x - 3.33} ${y[i] - slopes[i] / 3} ${x} ${y[i]}`;
  }
  return path;
}
const miniPaths = computed(() => lines.map((key) => curve(recent.value, key)));
const paths = computed(() => (minutes.value === 1 ? miniPaths.value : lines.map((key) => curve(series.value, key))));

function inspect(event: PointerEvent) {
  const area = (event.currentTarget as SVGSVGElement).getBoundingClientRect();
  cursor.value = Math.max(0, Math.min(60, Math.round(((event.clientX - area.left) * 60) / area.width)));
}
const point = computed(() => series.value[cursor.value ?? 60]);
</script>

<template>
  <Dialog @update:open="cursor = undefined">
    <DialogTrigger as-child>
      <SidebarMenuButton aria-label="View traffic">
        <Activity />
        Traffic
        <Expand class="ml-auto" />
      </SidebarMenuButton>
    </DialogTrigger>
    <svg viewBox="0 0 600 160" aria-hidden="true" class="w-full">
      <path
        v-for="(key, i) in lines"
        :key="key"
        :d="miniPaths[i]"
        fill="none"
        :stroke="colors[key]"
        vector-effect="non-scaling-stroke"
      />
    </svg>
    <div class="flex items-center justify-between gap-1 text-xs tabular-nums">
      <ArrowDown :size="14" />
      {{ formatRate(speed.down) }}
      <ArrowUp :size="14" />
      {{ formatRate(speed.up) }} {{ speedUnit }}
    </div>
    <DialogContent class="max-h-10/12 overflow-y-auto sm:max-w-2xl">
      <DialogHeader>
        <DialogTitle>Traffic</DialogTitle>
        <DialogDescription>Last {{ minutes }} min of download and upload speeds in {{ speedUnit }}</DialogDescription>
      </DialogHeader>
      <Tabs v-model="minutes">
        <TabsList aria-label="Time range">
          <TabsTrigger v-for="range in [1, 5, 15]" :key="range" :value="range">{{ range }} min</TabsTrigger>
        </TabsList>
      </Tabs>
      <div class="grid grid-cols-2 gap-4 sm:grid-cols-4">
        <Field v-for="item in stats" :key="item.title">
          <FieldTitle>
            <component :is="item.icon" :size="16" />
            {{ item.title }}
          </FieldTitle>
          <FieldDescription>{{ item.value }} {{ item.unit }}</FieldDescription>
        </Field>
      </div>
      <div class="flex gap-3">
        <div class="flex flex-col justify-between text-xs">
          <span v-for="tick in [4, 3, 2, 1, 0]" :key="tick">{{ (tick * ceiling) / 4 }}</span>
        </div>
        <svg
          viewBox="0 0 600 160"
          class="min-w-0 flex-1"
          role="img"
          aria-label="Download and upload speeds"
          @pointermove="inspect"
          @pointerleave="cursor = undefined"
          @pointercancel="cursor = undefined"
        >
          <line v-for="y in [0, 40, 80, 120, 160]" :key="y" x1="0" x2="600" :y1="y" :y2="y" stroke="var(--border)" />
          <path v-for="(key, i) in lines" :key="key" :d="paths[i]" fill="none" :stroke="colors[key]" stroke-width="2" />
          <line v-if="cursor !== undefined" :x1="cursor * 10" :x2="cursor * 10" y1="0" y2="160" stroke="currentColor" />
        </svg>
      </div>
      <div class="flex justify-between text-xs">
        <span v-for="i in [0, 30, 60]" :key="i">{{ formatTime(series[i].time) }}</span>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <Badge variant="secondary">{{ formatTime(point.time) }}</Badge>
        <Badge v-for="key in lines" :key="key" variant="outline">
          <Activity :color="colors[key]" />
          {{ key === "down" ? "Download" : "Upload" }} {{ formatRate(point[key]) }} {{ speedUnit }}
        </Badge>
      </div>
    </DialogContent>
  </Dialog>
</template>
