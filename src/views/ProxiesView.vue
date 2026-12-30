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
import { groupHealth } from "@/stores/health";

const client = useClientStore();
const search = ref("");
const grouped = ref(false);
const opened = ref<string>();
const showGroups = computed(() => grouped.value && client.groups.length > 0);
const health = client.health;
const routes = computed(() => groupHealth(
  client.nodes, client.groups, client.features.automatic ? client.nodes[client.selected] : undefined,
));
const groups = computed(() => routes.value.view(search.value, opened.value));
watch([showGroups, () => client.activeProfile?.id], () => {
  search.value = "";
  opened.value = undefined;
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
    <div v-if="client.groups.length" class="flex flex-wrap items-center justify-between gap-2">
      <Tabs
        :model-value="showGroups ? 'groups' : 'nodes'"
        @update:model-value="grouped = $event === 'groups'"
      >
        <TabsList aria-label="Proxy view">
          <TabsTrigger value="nodes">All nodes · {{ client.nodes.length }}</TabsTrigger>
          <TabsTrigger value="groups">Groups · {{ client.groups.length }}</TabsTrigger>
        </TabsList>
      </Tabs>
      <template v-if="showGroups && client.running">
        <div v-if="health.progress" class="flex items-center gap-2">
          <span role="status" class="text-muted-foreground text-xs">{{ health.progress.done }} / {{ health.progress.total }}</span>
          <Button variant="ghost" size="sm" @click="health.cancel">Stop tests</Button>
        </div>
        <Button v-else variant="ghost" size="sm" :disabled="client.busy || !groups.batch.length" @click="health.check(groups.batch)">
          {{ search.trim() ? "Test matches" : groups.expanded ? "Test group" : "Test all" }}
        </Button>
      </template>
    </div>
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
    <PolicyGroups v-else-if="showGroups" :groups="groups.visible" :routes="routes" :expanded="groups.expanded" @open="opened = $event" />
    <NodeList v-else-if="client.activeProfile" :search="search" />
    <Alert v-else>
      <AlertDescription>
        {{ client.desktop ? "Only direct connections are available" : "No nodes available" }}
        <Button variant="link" as-child><RouterLink to="/profiles">Add subscription</RouterLink></Button>
      </AlertDescription>
    </Alert>
  </section>
</template>
