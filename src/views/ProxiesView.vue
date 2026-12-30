<script setup lang="ts">
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { computed, ref, watch } from "vue";
import PolicyGroups from "@/components/PolicyGroups.vue";
import NodeList from "@/components/NodeList.vue";
import { modes } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const search = ref("");
const grouped = ref(false);
const showGroups = computed(() => grouped.value && client.groups.length > 0);
watch([showGroups, () => client.activeProfile?.id], () => {
  search.value = "";
});
</script>

<template>
  <section aria-label="Proxy nodes" class="grid min-w-0 grid-cols-1 gap-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <Tabs
        :model-value="client.mode"
        activation-mode="manual"
        @update:model-value="client.setMode($event as (typeof modes)[number])"
      >
        <TabsList aria-label="Proxy mode">
          <TabsTrigger
            v-for="mode in modes"
            :key="mode"
            :value="mode"
            :disabled="client.busy || (client.desktop && !client.running)"
          >
            {{ mode }}
          </TabsTrigger>
        </TabsList>
      </Tabs>
      <Input
        v-model="search"
        type="search"
        class="max-w-xs"
        :aria-label="showGroups ? 'Search groups' : 'Search nodes'"
        :placeholder="showGroups ? 'Group or member name' : 'Node or protocol'"
      />
    </div>
    <Tabs
      v-if="client.groups.length"
      :model-value="showGroups ? 'groups' : 'nodes'"
      @update:model-value="grouped = $event === 'groups'"
    >
      <TabsList aria-label="Proxy view">
        <TabsTrigger value="nodes">All nodes · {{ client.nodes.length }}</TabsTrigger>
        <TabsTrigger value="groups">Groups · {{ client.groups.length }}</TabsTrigger>
      </TabsList>
    </Tabs>
    <Alert v-if="client.features.automatic || client.direct">
      <AlertDescription v-if="client.features.automatic">
        AUTO is selecting the route.
        <Button as-child variant="link"><RouterLink to="/tools?tab=groups">Manage groups or switch to manual</RouterLink></Button>
      </AlertDescription>
      <AlertDescription v-else>Direct mode is on. Selecting a node switches to rule mode.</AlertDescription>
    </Alert>
    <Alert v-if="client.desktop && !client.running">
      <AlertDescription>{{ client.busy ? "Starting Mihomo…" : "Core stopped" }}</AlertDescription>
    </Alert>
    <PolicyGroups v-else-if="showGroups" :key="client.activeProfile?.id" :search="search" />
    <NodeList v-else-if="client.activeProfile" :search="search" />
    <Alert v-else>
      <AlertDescription>
        {{ client.desktop ? "Only direct connections are available" : "No nodes available" }}
        <Button variant="link" as-child><RouterLink to="/profiles">Add subscription</RouterLink></Button>
      </AlertDescription>
    </Alert>
  </section>
</template>
