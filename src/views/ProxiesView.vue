<script setup lang="ts">
import { ref } from "vue";
import { Search } from "@lucide/vue";
import NodeList from "@/components/NodeList.vue";
import { modes } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const search = ref("");
</script>

<template>
  <section aria-label="代理节点">
    <div class="list-toolbar">
      <div class="segment" role="group" aria-label="代理模式">
        <button v-for="mode in modes" :key="mode" :aria-pressed="client.mode === mode"
          :disabled="client.busy || (client.desktop && !client.running)" @click="client.setMode(mode)">{{ mode }}</button>
      </div>
      <label class="list-search">
        <Search :size="15" />
        <input v-model="search" type="search" aria-label="搜索节点" placeholder="搜索节点或协议" />
      </label>
    </div>
    <p v-if="client.direct" class="mb-3 text-sm text-muted-foreground">当前为直连模式，选择节点后将切换到规则模式。</p>
    <p v-if="client.desktop && !client.running" class="panel empty-list">{{ client.busy ? "正在启动 Mihomo…" : "内核已停止" }}</p>
    <NodeList v-else-if="client.activeProfile" :search="search" />
    <p v-else class="panel empty-list">{{ client.desktop ? "当前仅支持直连，" : "暂无可用节点，" }}<RouterLink class="underline" to="/profiles">添加订阅</RouterLink></p>
  </section>
</template>
