<script setup lang="ts">
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { FieldDescription, FieldError } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { computed, onUnmounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { Check, Copy, Pause, Play, Trash2 } from "@lucide/vue";
import ConfirmAction from "@/components/ConfirmAction.vue";
import { levels, type LogEntry, type LogLevel } from "@/lib/activity";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const route = useRoute();
const router = useRouter();
const level = ref<LogLevel | "all">("all");
const search = ref("");
const paused = ref<LogEntry[]>();
const confirm = ref<InstanceType<typeof ConfirmAction>>();
const copied = ref<number>();
const failed = ref(false);
let feedback: number;
onUnmounted(() => window.clearTimeout(feedback));

watch(
  () => route.query.target,
  (target) => {
    if (typeof target === "string") search.value = target;
  },
  { immediate: true },
);

function changeSearch(value: string) {
  search.value = value;
  if (route.query.target) void router.replace({ name: "logs" });
}

const visible = computed(() => {
  const term = search.value.trim().toLowerCase();
  return (paused.value ?? client.logs).filter((item) => {
    if (level.value !== "all" && item.level !== level.value) return false;
    if (route.query.target && term === route.query.target) return item.message.split(" ").includes(term);
    return [item.time, item.source, item.message, item.level, levels[item.level]].some((text) =>
      text.toLowerCase().includes(term),
    );
  });
});

function clearLogs() {
  client.clearLogs();
  paused.value = undefined;
}

async function copy(item: LogEntry) {
  failed.value = false;
  try {
    const text = [item.time, item.level, item.source, item.message].join(" ");
    if (navigator.clipboard) {
      await navigator.clipboard.writeText(text);
    } else {
      // The HTTP development origin may not expose the Clipboard API.
      const field = document.createElement("textarea");
      const previous = document.activeElement;
      field.className = "sr-only";
      field.value = text;
      document.body.append(field);
      try {
        field.select();
        failed.value = !document.execCommand("copy");
      } finally {
        field.remove();
        if (previous instanceof HTMLElement) previous.focus({ preventScroll: true });
      }
    }
    if (!failed.value) copied.value = item.id;
  } catch {
    failed.value = true;
  }
  window.clearTimeout(feedback);
  feedback = window.setTimeout(() => {
    copied.value = undefined;
    failed.value = false;
  }, 2200);
}
</script>

<template>
  <section class="grid grid-cols-1 gap-4" aria-label="Activity logs">
    <div class="flex flex-wrap items-center gap-3">
      <Tabs v-model="level">
        <TabsList aria-label="Log level">
          <TabsTrigger value="all">All</TabsTrigger>
          <TabsTrigger v-for="(label, key) in levels" :key="key" :value="key">{{ label }}</TabsTrigger>
        </TabsList>
      </Tabs>
      <Input
        class="min-w-0 max-w-xs flex-1 basis-40"
        type="search"
        aria-label="Search logs"
        placeholder="Search messages or sources"
        :model-value="search"
        @update:model-value="changeSearch(String($event))"
      />
      <div class="flex gap-2">
        <Button
          size="icon-sm"
          variant="outline"
          :aria-pressed="!!paused"
          :title="paused ? 'Resume' : 'Pause'"
          :aria-label="paused ? 'Resume' : 'Pause'"
          @click="paused = paused ? undefined : client.logs.slice()"
        >
          <Play v-if="paused" :size="16" />
          <Pause v-else :size="16" />
        </Button>
        <Button
          size="icon-sm"
          variant="outline"
          title="Clear logs"
          aria-label="Clear logs"
          :disabled="!client.logs.length"
          @click="confirm?.open()"
        >
          <Trash2 :size="16" />
        </Button>
      </div>
    </div>
    <FieldDescription v-if="paused" role="status">Updates paused. Resume to see new entries.</FieldDescription>
    <FieldError v-if="failed">Clipboard unavailable. Select and copy the text manually.</FieldError>
    <Card class="min-w-0">
      <CardContent>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Time</TableHead>
              <TableHead>Level</TableHead>
              <TableHead>Source</TableHead>
              <TableHead>Message · {{ visible.length }}</TableHead>
              <TableHead class="text-right"><span class="sr-only">Copy</span></TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow v-for="item in visible" :key="item.id">
              <TableCell>
                <time>{{ item.time }}</time>
              </TableCell>
              <TableCell>
                <Badge :variant="item.level === 'error' ? 'destructive' : item.level === 'warn' ? 'default' : 'secondary'">
                  {{ levels[item.level] }}
                </Badge>
              </TableCell>
              <TableCell>{{ item.source }}</TableCell>
              <TableCell class="whitespace-normal wrap-anywhere">{{ item.message }}</TableCell>
              <TableCell class="text-right">
                <Button size="icon-sm" variant="ghost" title="Copy log entry" aria-label="Copy log entry" @click="copy(item)">
                  <Check v-if="copied === item.id" :size="15" />
                  <Copy v-else :size="14" />
                </Button>
              </TableCell>
            </TableRow>
          </TableBody>
        </Table>
        <p v-if="!visible.length" class="py-4 text-center">
          {{ (paused ?? client.logs).length ? "No matching entries" : "No log entries" }}
          <Button
            v-if="level !== 'all' || search"
            variant="link"
            @click="
              level = 'all';
              changeSearch('');
            "
          >
            Clear filters
          </Button>
        </p>
      </CardContent>
    </Card>
    <ConfirmAction ref="confirm" title="Clear logs?" action="Clear" @confirm="clearLogs">
      This will delete all {{ client.logs.length }} log entries from this session, including entries hidden by filters.
    </ConfirmAction>
  </section>
</template>
