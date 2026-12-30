<script setup lang="ts">
import { computed } from "vue";
import { Signal } from "@lucide/vue";
import { Badge } from "@/components/ui/badge";
import { latencyTone, type LatencyResult } from "@/stores/health";

const props = defineProps<{ delay: LatencyResult | null; testing?: boolean; plain?: boolean }>();
const tone = computed(() => latencyTone(props.delay));
const failures = { timeout: "Timeout", unavailable: "Unavailable", error: "Check failed" };
const failure = computed(() => typeof props.delay === "string" ? failures[props.delay] : "Unavailable");
const colors = {
  low: "text-green-700 dark:text-green-400",
  high: "text-yellow-700 dark:text-yellow-300",
  failed: "text-destructive",
  unknown: "text-muted-foreground",
};
</script>

<template>
  <span v-if="plain" class="tabular-nums" :class="testing ? 'text-muted-foreground' : colors[tone]">
    {{ testing ? "Testing…" : tone === "unknown" ? "—" : tone === "failed" ? failure : delay + " ms" }}
  </span>
  <Badge v-else-if="testing" variant="outline">Testing</Badge>
  <Badge v-else-if="tone === 'failed'" variant="destructive">
    {{ failure }}
  </Badge>
  <Badge
    v-else-if="tone !== 'unknown'"
    variant="outline"
    :class="tone === 'low'
      ? 'border-green-600/25 bg-green-500/10 text-green-700 dark:text-green-400'
      : 'border-yellow-600/30 bg-yellow-300/25 text-yellow-800 dark:bg-yellow-400/15 dark:text-yellow-300'"
  >
    <Signal />{{ delay }} ms
  </Badge>
  <span v-else class="text-muted-foreground" title="Untested">—</span>
</template>
