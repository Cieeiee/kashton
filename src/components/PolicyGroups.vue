<script setup lang="ts">
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { computed, ref } from "vue";
import { Check, ChevronDown, Layers3 } from "@lucide/vue";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const props = defineProps<{ search: string }>();
const opened = ref<string>();
const kinds: Record<string, string> = {
  select: "Manual selection",
  "url-test": "URL test",
  fallback: "Fallback",
  "load-balance": "Load balance",
};
const groupNames = computed(() => new Set(client.groups.map((g) => g.name)));
const visible = computed(() => {
  const term = props.search.trim().toLowerCase();
  return client.groups.flatMap((g, i) => {
    const members =
      !term || g.name.toLowerCase().includes(term) ? g.members : g.members.filter((n) => n.toLowerCase().includes(term));
    if (!members.length) return [];
    return [{ ...g, members, main: i === 0, manual: g.type === "select" && !(i === 0 && client.features.automatic) }];
  });
});
</script>

<template>
  <Card aria-label="Subscription groups">
    <CardHeader>
      <CardTitle>Groups</CardTitle>
      <CardDescription>The main group controls global mode and quick node selection. In rule mode, each group can use a node or another group.</CardDescription>
    </CardHeader>
    <CardContent class="grid grid-cols-1 gap-2">
      <Collapsible
        v-for="g in visible"
        :key="g.name"
        :open="opened === g.name"
        @update:open="opened = $event ? g.name : undefined"
      >
        <CollapsibleTrigger as-child>
          <Button variant="outline" class="w-full justify-start">
            <span class="truncate" :title="g.name">{{ g.name }}</span>
            <Badge variant="secondary">{{ g.main ? "Main group" : kinds[g.type] }} · {{ g.members.length }}</Badge>
            <span class="ml-auto truncate" :title="g.now ?? ''">{{ g.now || kinds[g.type] }}</span>
            <ChevronDown />
          </Button>
        </CollapsibleTrigger>
        <CollapsibleContent>
          <div role="group" :aria-label="g.name" class="grid gap-2 py-3 sm:grid-cols-2 lg:grid-cols-3">
            <Button
              v-for="member in g.members"
              :key="member"
              :title="member"
              :variant="member === g.now ? 'default' : 'outline'"
              :disabled="!g.manual || client.busy"
              :aria-pressed="member === g.now"
              @click="client.selectGroup(g.name, member)"
            >
              <Layers3 v-if="groupNames.has(member)" aria-label="Groups" />
              <span class="truncate">{{ member }}</span>
              <Check v-if="member === g.now" />
            </Button>
          </div>
        </CollapsibleContent>
      </Collapsible>
      <CardDescription v-if="!visible.length">No matching groups or members</CardDescription>
    </CardContent>
  </Card>
</template>
