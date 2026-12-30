<script setup lang="ts">
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardDescription } from "@/components/ui/card";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import LatencyBadge from "@/components/LatencyBadge.vue";
import { computed } from "vue";
import { Check, ChevronRight } from "@lucide/vue";
import { useClientStore } from "@/stores/client";
import type { PolicyGroup } from "@/stores/demo";
import type { groupHealth } from "@/stores/health";

const client = useClientStore();
const health = client.health;
const props = defineProps<{
  groups: PolicyGroup[];
  expanded?: PolicyGroup;
  routes: ReturnType<typeof groupHealth>;
}>();
const emit = defineEmits<{ open: [name?: string] }>();
const headers = computed(() => props.groups.map(g => ({
  ...g,
  manual: g.type === "select" && !(g.name === client.groups[0]?.name && client.features.automatic),
  active: props.routes.current(g.name),
})));
const rows = computed(() => props.expanded?.members.map(name => {
  const active = props.routes.current(name);
  const nested = props.routes.policies.has(name);
  return {
    name, active,
    test: nested ? "Test group " + name : "Test " + name,
    targets: props.routes.targets([name]),
  };
}) ?? []);
</script>

<template>
  <Alert v-if="health.error" variant="destructive"><AlertDescription>{{ health.error }}</AlertDescription></Alert>
  <Card v-if="headers.length" class="gap-0 divide-y py-0" aria-label="Subscription groups">
    <Collapsible
      v-for="g in headers"
      :key="g.name"
      :open="expanded?.name === g.name"
      @update:open="emit('open', $event ? g.name : undefined)"
    >
      <CollapsibleTrigger as-child>
        <Button variant="ghost" class="h-11 w-full min-w-0 justify-start gap-3 px-4" :title="g.name">
          <ChevronRight class="text-muted-foreground" :class="{ 'rotate-90': expanded?.name === g.name }" />
          <span class="truncate font-semibold">{{ g.name }}</span>
          <span v-if="!g.manual" class="text-muted-foreground">Auto</span>
          <template v-if="expanded?.name !== g.name">
            <span class="text-muted-foreground ml-auto max-w-1/2 truncate" :title="g.now ?? ''">{{ g.now }}</span>
            <LatencyBadge v-if="g.active" plain :delay="health.result(g.active)" :testing="health.testing.has(g.active.name)" />
          </template>
        </Button>
      </CollapsibleTrigger>
      <CollapsibleContent>
        <div role="group" :aria-label="g.name" class="py-1">
          <div v-for="row in rows" :key="row.name" class="hover:bg-muted/50 flex items-center pl-8">
            <Button
              variant="ghost" class="min-w-0 flex-1 justify-start gap-3 px-0"
              :disabled="!g.manual || client.busy" :title="row.name" :aria-pressed="row.name === g.now"
              @click="client.selectGroup(g.name, row.name)"
            >
              <Check :class="{ invisible: row.name !== g.now }" />
              <span class="truncate" :class="{ 'font-semibold': row.name === g.now }">{{ row.name }}</span>
            </Button>
            <Button
              v-if="row.targets.length"
              variant="ghost" class="px-4 hover:underline focus-visible:underline"
              :disabled="!client.running || client.busy || !!health.progress"
              :aria-label="row.test" :title="row.test"
              @click="health.check(row.targets)"
            >
              <LatencyBadge
                plain :delay="row.active ? health.result(row.active) : null"
                :testing="health.testing.has(row.active?.name ?? row.name)"
              />
            </Button>
          </div>
        </div>
      </CollapsibleContent>
    </Collapsible>
  </Card>
  <CardDescription v-else>No matching groups or members</CardDescription>
</template>
