<script setup lang="ts">
import { formatCount } from "@/lib/utils";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Progress } from "@/components/ui/progress";
import { Switch } from "@/components/ui/switch";
import { Table, TableBody, TableCell, TableEmpty, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { computed, ref, watch } from "vue";
import { ArrowDown, ArrowUp, ArrowUpDown, Check, Gauge, LoaderCircle, Signal, Square } from "@lucide/vue";
import { useClientStore } from "@/stores/client";
import { compareLatency } from "@/stores/health";

const client = useClientStore();
const health = client.health;
const props = defineProps<{ search: string }>();
const order = ref(0);
const provider = ref("");
const sources = computed(() => [...new Set(client.nodes.map((n) => n.provider).filter((name): name is string => !!name))]);
watch(sources, (names) => {
  if (!names.includes(provider.value)) provider.value = "";
});
watch(
  () => client.activeProfile?.id,
  () => {
    provider.value = "";
  },
);
const sortHint = computed(() => (order.value === 0 ? "Sort by lowest latency" : order.value === 1 ? "Sort by highest latency" : "Restore subscription order"));
const term = computed(() => props.search.trim().toLowerCase());
const unavailable = { timeout: "Timeout", unavailable: "Unavailable", error: "Check failed" };
const disabled = computed(() => !client.running || client.busy || !!health.progress);

const visible = computed(() => {
  const matches = client.nodes
    .map((node, index) => ({ node, index }))
    .filter(
      ({ node }) =>
        (!provider.value || provider.value === node.provider) &&
        (node.name + " " + node.protocol).toLowerCase().includes(term.value),
    );
  if (order.value && client.running) {
    matches.sort((a, b) => compareLatency(health.sortKey(a.node), health.sortKey(b.node), order.value) || a.index - b.index);
  }
  return matches;
});
const rows = computed(() =>
  visible.value.map(({ node, index }) => ({
    node,
    index,
    delay: client.running ? health.result(node) : null,
    selected: !client.direct && client.selected === index,
  })),
);
const summary = computed(() => {
  const total = rows.value.length;
  const ok = rows.value.filter((row) => typeof row.delay === "number").length;
  const unknown = rows.value.filter((row) => row.delay === null).length;
  const failed = total - ok - unknown;
  return [formatCount(total, "node"), ok && ok + " available", failed && failed + " failed", unknown && unknown + " untested"]
    .filter(Boolean)
    .join(" · ");
});
</script>

<template>
  <Card class="min-w-0">
    <CardHeader>
      <div class="flex flex-wrap items-center justify-between gap-4">
        <div class="grid min-w-0 gap-2">
          <CardTitle class="truncate" :title="client.activeProfile?.name">{{ client.activeProfile?.name }}</CardTitle>
          <CardDescription role="status">
            <template v-if="health.progress">Testing {{ health.progress.done }} / {{ health.progress.total }}</template>
            <template v-else>{{ summary }}</template>
          </CardDescription>
        </div>
        <div class="flex flex-wrap items-center gap-3">
          <Label for="auto-check" title="Check all nodes in this subscription now and every 5 minutes">
            Auto check{{ health.automatic ? " · 5 min" : "" }}
          </Label>
          <Switch
            id="auto-check"
            v-model="health.automatic"
            :disabled="!client.running || client.busy || (!!health.progress && !health.automatic)"
          />
          <Button v-if="health.progress" size="sm" variant="outline" @click="health.cancel">
            <Square />
            Stop tests
          </Button>
          <Button
            v-else
            size="sm"
            variant="outline"
            :disabled="disabled || !visible.length"
            @click="health.check(visible.map((row) => row.node))"
          >
            <Gauge />
            {{ term || provider ? "Test matches" : "Test all" }}
          </Button>
        </div>
      </div>
      <Progress
        v-if="health.progress"
        :model-value="(health.progress.done / health.progress.total) * 100"
        aria-label="Test progress"
      />
      <Alert v-if="health.error" variant="destructive">
        <AlertDescription>{{ health.error }}</AlertDescription>
      </Alert>
    </CardHeader>
    <CardContent class="grid min-w-0 grid-cols-1 gap-4">
      <div v-if="client.activeProfile?.providerCount" class="flex flex-wrap items-center gap-3">
        <Label for="node-provider">Provider</Label>
        <NativeSelect id="node-provider" v-model="provider" class="max-w-56">
          <NativeSelectOption value="">All providers</NativeSelectOption>
          <NativeSelectOption v-for="name in sources" :key="name" :value="name">
            {{ name === "sub-" + client.activeProfile.id ? "Inline nodes" : name }}
          </NativeSelectOption>
        </NativeSelect>
      </div>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Node</TableHead>
            <TableHead>Protocol</TableHead>
            <TableHead :aria-sort="order === 0 ? 'none' : order === 1 ? 'ascending' : 'descending'">
              <Button
                variant="ghost"
                size="sm"
                :disabled="!client.running"
                :aria-label="sortHint"
                :title="sortHint"
                @click="order = order === 0 ? 1 : order === 1 ? -1 : 0"
              >
                Latency
                <component v-if="client.running" :is="order === 0 ? ArrowUpDown : order === 1 ? ArrowUp : ArrowDown" />
              </Button>
            </TableHead>
            <TableHead class="text-right">Test</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          <TableRow
            v-for="{ node, index, selected, delay } in rows"
            :key="node.name"
            :data-state="selected ? 'selected' : undefined"
            @click="!client.busy && !client.features.automatic && client.selectNode(index)"
          >
            <TableCell>
              <Button variant="ghost" size="sm" :aria-pressed="selected" :disabled="client.busy || client.features.automatic">
                <Check v-if="selected" aria-label="Current node" />
                <Badge v-if="node.country" variant="outline">{{ node.country.toUpperCase() }}</Badge>
                <span class="max-w-48 truncate lg:max-w-96" :title="node.name">{{ node.name }}</span>
              </Button>
            </TableCell>
            <TableCell>
              <Badge variant="secondary">{{ node.protocol }}</Badge>
            </TableCell>
            <TableCell>
              <Badge v-if="health.testing.has(node.name)" variant="outline">Testing</Badge>
              <Badge
                v-else-if="typeof delay === 'number'"
                :variant="delay >= 300 ? 'destructive' : delay >= 150 ? 'secondary' : 'outline'"
              >
                <Signal />
                {{ delay }} ms
              </Badge>
              <Badge v-else-if="delay" variant="destructive">{{ unavailable[delay] }}</Badge>
              <span v-else :title="client.running ? 'Untested' : 'Stopped'">—</span>
            </TableCell>
            <TableCell class="text-right" @click.stop>
              <Button
                variant="ghost"
                size="icon-sm"
                :disabled="disabled"
                :aria-label="'Test ' + node.name"
                :title="'Test ' + node.name"
                @click="health.check([node])"
              >
                <LoaderCircle v-if="health.testing.has(node.name)" class="motion-safe:animate-spin" />
                <Gauge v-else />
              </Button>
            </TableCell>
          </TableRow>
          <TableEmpty v-if="!visible.length" :colspan="4">No matching nodes</TableEmpty>
        </TableBody>
      </Table>
    </CardContent>
  </Card>
</template>
