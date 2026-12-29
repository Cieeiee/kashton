<script setup lang="ts">
import { computed, ref } from "vue";
import { Search } from "@lucide/vue";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const search = ref("");
const visible = computed(() => {
  const term = search.value.trim().toLowerCase();
  return client.rules.filter(rule => [rule.type, rule.match, rule.policy].some(value => value.toLowerCase().includes(term)));
});
</script>

<template>
  <section aria-label="分流规则">
    <div class="list-toolbar">
      <p class="text-sm text-muted-foreground">
        {{ !client.running ? "已停止" : client.mode === "规则" ? "按顺序匹配" : client.mode + "模式下不生效" }}
        · {{ visible.length }} 条
      </p>
      <label class="list-search">
        <Search :size="15" />
        <input v-model="search" type="search" aria-label="搜索规则" placeholder="搜索规则或策略" />
      </label>
    </div>
    <div class="data-list">
      <table class="rule-table" :class="{ 'text-muted-foreground': client.mode !== '规则' || !client.running }">
        <thead class="list-heading">
          <tr><th>规则类型</th><th>匹配内容</th><th>策略</th></tr>
        </thead>
        <tbody>
          <tr v-for="rule in visible" :key="rule.type + rule.match">
            <td><code>{{ rule.type }}</code></td>
            <td>{{ rule.match }}</td>
            <td>{{ rule.policy }}</td>
          </tr>
        </tbody>
      </table>
      <p v-if="!visible.length" class="empty-list">没有匹配的规则</p>
    </div>
  </section>
</template>
