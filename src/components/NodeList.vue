<script setup lang="ts">
import { computed, ref } from "vue";
import { ArrowDown, ArrowUp, ArrowUpDown, Check, Signal } from "@lucide/vue";
import NodeFlag from "@/components/NodeFlag.vue";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const props = defineProps<{ search: string }>();
const order = ref(0);

const visible = computed(() => {
  const term = props.search.trim().toLowerCase();
  const matches = client.nodes.map((node, index) => ({ ...node, index }))
    .filter(node => (node.name + " " + node.protocol).toLowerCase().includes(term));
  if (order.value && client.running) matches.sort((a, b) => order.value * (a.latency - b.latency));
  return matches;
});
</script>

<template>
  <div class="data-list">
    <div class="node-row list-heading">
      <span class="truncate" :title="client.activeProfile?.name">{{ client.activeProfile?.name }} · {{ visible.length }} 个节点</span>
      <span>协议</span>
      <button class="latency-sort" :disabled="!client.running" aria-label="按延迟排序"
        @click="order = order === 0 ? 1 : order === 1 ? -1 : 0">
        延迟
        <component v-if="client.running" :is="order === 0 ? ArrowUpDown : order === 1 ? ArrowUp : ArrowDown" :size="13" />
      </button>
    </div>
    <button v-for="node in visible" :key="node.name" class="node-row node-option"
      :aria-pressed="!client.direct && client.selected === node.index" :disabled="client.busy" @click="client.selectNode(node.index)">
      <span class="node-title"><NodeFlag v-if="node.country" :country="node.country" />{{ node.name }}</span>
      <span class="protocol">{{ node.protocol }}</span>
      <span v-if="client.running && node.latency > 0" class="latency"><Signal :size="15" />{{ node.latency }} ms</span>
      <span v-else class="text-muted-foreground">—</span>
      <Check v-if="!client.direct && client.selected === node.index" :size="17" aria-label="当前节点" />
    </button>
    <p v-if="!visible.length" class="empty-list">没有匹配的节点</p>
  </div>
</template>
