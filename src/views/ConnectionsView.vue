<script setup lang="ts">
import { formatCount } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Dialog, DialogDescription, DialogHeader, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { FieldDescription } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { computed, ref, watch } from "vue";
import {
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronUp,
  Cloud,
  Code2,
  Folder,
  Globe2,
  ListFilter,
  Network,
  Unplug,
  Video,
  X,
} from "@lucide/vue";
import ConfirmAction from "@/components/ConfirmAction.vue";
import { duration, formatRate, speedUnit } from "@/lib/activity";
import { formatTime } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const protocols = ["All", "TCP", "UDP"];
const protocol = ref("All");
const search = ref("");
const sort = ref<"down" | "up" | "startedAt">();
const descending = ref(true);
const details = ref(false);
const selectedId = ref<string>();
const selected = computed(() => client.connections.find((item) => item.id === selectedId.value));
watch(selected, (value) => {
  if (!value) details.value = false;
});
const batch = ref<string[]>();
const unfiltered = computed(() => protocol.value === "All" && !search.value.trim());
const confirm = ref<InstanceType<typeof ConfirmAction>>();
const icons: Record<string, typeof Globe2> = {
  "Cloud sync": Cloud,
  "Video call": Video,
  "File sharing": Folder,
  "Code editor": Code2,
  "System service": Network,
};
const columns = [
  { key: "down", label: "Download", icon: ArrowDown },
  { key: "up", label: "Upload", icon: ArrowUp },
  { key: "startedAt", label: "Duration", icon: null },
] as const;

const filtered = computed(() => {
  const term = search.value.trim().toLowerCase();
  const rows = client.connections.filter(
    (item) =>
      (protocol.value === "All" || item.protocol === protocol.value) &&
      [item.host + ":" + item.port, item.process, item.outbound, item.source, item.rule, item.protocol].some((text) =>
        text.toLowerCase().includes(term),
      ),
  );
  const key = sort.value;
  if (key) {
    const direction = (descending.value ? -1 : 1) * (key === "startedAt" ? -1 : 1);
    rows.sort((a, b) => (a[key] - b[key]) * direction);
  }
  return rows;
});

function sortBy(key: (typeof columns)[number]["key"]) {
  if (sort.value !== key) {
    sort.value = key;
    descending.value = true;
  } else if (descending.value) descending.value = false;
  else sort.value = undefined;
}

function inspect(id: string) {
  selectedId.value = id;
  details.value = true;
}

function disconnect(ids: string[]) {
  details.value = false;
  client.disconnect(ids);
}

function resetFilters() {
  protocol.value = "All";
  search.value = "";
}
</script>

<template>
  <section class="grid grid-cols-1 gap-4" aria-label="Connection manager">
    <div class="flex flex-wrap items-center gap-3">
      <Tabs v-model="protocol">
        <TabsList aria-label="Filter by protocol">
          <TabsTrigger v-for="type in protocols" :key="type" :value="type">{{ type }}</TabsTrigger>
        </TabsList>
      </Tabs>
      <Input
        class="min-w-0 max-w-xs flex-1 basis-40"
        v-model="search"
        type="search"
        aria-label="Search connections"
        placeholder="Host, process or node"
      />
      <Button
        size="sm"
        variant="outline"
        class="ml-auto"
        :disabled="client.busy || !filtered.length"
        @click="
          batch = unfiltered ? undefined : filtered.map((item) => item.id);
          confirm?.open();
        "
      >
        <Unplug />
        {{ unfiltered ? "Disconnect all" : "Disconnect matches" }}
      </Button>
    </div>

    <Card class="min-w-0">
      <CardContent>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Destination · {{ filtered.length }}</TableHead>
              <TableHead>Outbound</TableHead>
              <TableHead
                v-for="col in columns"
                :key="col.key"
                :aria-sort="sort === col.key ? (descending ? 'descending' : 'ascending') : 'none'"
              >
                <Button size="sm" variant="ghost" @click="sortBy(col.key)">
                  <component v-if="col.icon" :is="col.icon" :size="13" />
                  {{ col.label }}
                  <component v-if="sort === col.key" :is="descending ? ChevronDown : ChevronUp" :size="12" />
                </Button>
              </TableHead>
              <TableHead class="text-right"><span class="sr-only">Disconnect</span></TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow v-for="item in filtered" :key="item.id" @click="inspect(item.id)">
              <TableCell>
                <Button size="sm" variant="link" aria-haspopup="dialog">
                  <span><component :is="icons[item.process] ?? Globe2" :size="16" /></span>
                  <span class="max-w-52 truncate text-left">
                    <span>{{ item.host }}</span>
                  </span>
                </Button>
                <FieldDescription>{{ item.process }} · {{ item.protocol }}</FieldDescription>
              </TableCell>
              <TableCell>
                <span>{{ item.outbound }}</span>
                <FieldDescription>{{ item.rule }}</FieldDescription>
              </TableCell>
              <TableCell>
                <span>{{ formatRate(item.down) }}</span>
                {{ speedUnit }}
              </TableCell>
              <TableCell>
                <span>{{ formatRate(item.up) }}</span>
                {{ speedUnit }}
              </TableCell>
              <TableCell>{{ duration(Math.max(0, client.now - item.startedAt)) }}</TableCell>
              <TableCell class="text-right">
                <Button
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  :aria-label="'Disconnect ' + item.host"
                  title="Disconnect"
                  @click.stop="disconnect([item.id])"
                >
                  <X :size="15" />
                </Button>
              </TableCell>
            </TableRow>
          </TableBody>
        </Table>
        <p v-if="!filtered.length" class="py-4 text-center">
          <template v-if="!client.running">{{ client.desktop ? "Core stopped" : "Demo stopped" }}</template>
          <template v-else-if="!client.connections.length">
            No active connections
            <Button
              v-if="!client.desktop"
              variant="link"
              @click="
                resetFilters();
                client.reconnect();
              "
            >
              Simulate connections
            </Button>
          </template>
          <template v-else>
            No matching connections
            <Button variant="link" @click="resetFilters">Clear filters</Button>
          </template>
        </p>
      </CardContent>
    </Card>

    <Dialog v-model:open="details" @update:open="!$event && (selectedId = undefined)">
      <DialogContent v-if="selected" class="max-h-10/12 overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Connection details</DialogTitle>
          <DialogDescription class="wrap-anywhere">{{ selected.host }}:{{ selected.port }}</DialogDescription>
        </DialogHeader>
        <dl class="grid grid-cols-2 gap-3 text-sm wrap-anywhere">
          <dt>Source</dt>
          <dd>{{ selected.source }}</dd>
          <dt>Process / protocol</dt>
          <dd>{{ selected.process }} · {{ selected.protocol }}</dd>
          <dt>Outbound / rule</dt>
          <dd>{{ selected.outbound }} · {{ selected.rule }}</dd>
          <dt>Download / upload</dt>
          <dd>{{ formatRate(selected.down) }} / {{ formatRate(selected.up) }} {{ speedUnit }}</dd>
          <dt>Connected at</dt>
          <dd>{{ formatTime(selected.startedAt) }} · {{ duration(Math.max(0, client.now - selected.startedAt)) }}</dd>
        </dl>
        <div class="flex items-center justify-between">
          <Button as-child variant="link">
            <RouterLink :to="{ name: 'logs', query: { target: selected.host + ':' + selected.port } }">
              <ListFilter :size="15" />
              View related logs
            </RouterLink>
          </Button>
          <Button size="sm" variant="outline" @click="disconnect([selected.id])">Disconnect</Button>
        </div>
      </DialogContent>
    </Dialog>

    <ConfirmAction
      ref="confirm"
      title="Disconnect connections?"
      action="Disconnect"
      @confirm="batch ? disconnect(batch) : client.disconnectAll()"
    >
      <template v-if="batch">Disconnect the {{ formatCount(batch.length, "connection") }} that matched the filter? Other connections will stay open.</template>
      <template v-else>This will close all connections, including any opened just before you confirm.</template>
    </ConfirmAction>
  </section>
</template>
