<script setup lang="ts">
import { Button } from "@/components/ui/button";
import { Card, CardAction, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { FieldContent, FieldDescription, FieldError, FieldTitle } from "@/components/ui/field";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { computed, ref, watch } from "vue";
import { Gauge, Layers3, RefreshCw } from "@lucide/vue";
import { useClientStore } from "@/stores/client";
import LatencyBadge from "@/components/LatencyBadge.vue";
import { useController, type Provider, type ProxyInfo } from "@/lib/controller";

const client = useClientStore();
const { pending, feedback, failed, run, api } = useController();
const modes = { group: "Groups", proxy: "All proxies", provider: "Providers" } as const;
const mode = ref<keyof typeof modes>("group");
const providers = ref<Record<string, Provider>>({});
const provider = ref("");
const names = ref<string[]>([]);
const name = ref("");
const node = ref("");
const info = ref<ProxyInfo>();
const delays = ref<Record<string, number>>({});
const rows = computed(() => Object.entries(delays.value).sort((a, b) => (a[1] || Infinity) - (b[1] || Infinity)));
const busy = computed(() => pending.value || client.busy || !client.running);
const automatic = computed(() => ["URLTest", "Fallback"].includes(info.value?.type ?? ""));

async function detail() {
  info.value = undefined;
  delays.value = {};
  if (!name.value) return;
  info.value = await api<ProxyInfo>(
    mode.value === "provider"
      ? { kind: "providerNode", provider: provider.value, name: name.value }
      : { kind: mode.value, name: name.value },
  );
  node.value = info.value?.fixed || info.value?.now || info.value?.all?.[0] || "";
}

async function load() {
  names.value = [];
  info.value = undefined;
  delays.value = {};
  if (!client.running) return;
  if (mode.value === "provider") {
    providers.value = (await api<{ providers: Record<string, Provider> }>({ kind: "providers" })).providers ?? {};
    if (!Object.keys(providers.value).includes(provider.value)) provider.value = Object.keys(providers.value)[0] || "";
    names.value = providers.value[provider.value]?.proxies?.map((p) => p.name) ?? [];
  } else {
    const { proxies } = await api<{ proxies: ProxyInfo[] | Record<string, ProxyInfo> }>({
      kind: mode.value === "group" ? "groups" : "proxies",
    });
    names.value = Object.values(proxies ?? {})
      .map((p) => p.name)
      .sort();
  }
  if (!names.value.includes(name.value)) name.value = names.value[0] || "";
  await detail();
}
watch([mode, () => client.running], () => run(load), { immediate: true });

function toggle() {
  run(async () => {
    if (!(await client.configureFeatures({ automatic: !client.features.automatic }))) return false;
    name.value = client.features.automatic ? "AUTO" : (client.groups[0]?.name ?? "PROXY");
    await load();
  }, "Routing mode updated");
}
function pin(clear: boolean) {
  run(
    async () => {
      await api(clear ? { kind: "unfix", name: name.value } : { kind: "pin", name: name.value, node: node.value });
      await detail();
    },
    clear ? "Automatic selection restored" : "Node pinned",
  );
}
function reloadProvider() {
  run(async () => {
    await api({ kind: "reloadProvider", name: provider.value });
    await client.reload();
    await load();
  }, "Local provider reloaded");
}
function test() {
  run(async () => {
    delays.value = {};
    if (mode.value === "provider") {
      await api({ kind: "checkProvider", name: provider.value });
      await load();
      delays.value = Object.fromEntries(
        providers.value[provider.value]?.proxies.map((p) => [p.name, p.history?.[p.history.length - 1]?.delay ?? 0]) ?? [],
      );
    } else if (mode.value === "group") {
      delays.value = await api<Record<string, number>>({ kind: "groupDelay", name: name.value });
    } else {
      const { delay } = await api<{ delay: number }>({ kind: "proxyDelay", name: name.value });
      delays.value = { [name.value]: delay };
    }
  }, "Check complete");
}
</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <Layers3 />
        Proxy details
      </CardTitle>
      <CardAction>
        <Button size="sm" variant="ghost" :disabled="busy" @click="run(load)">
          <RefreshCw />
          Refresh
        </Button>
      </CardAction>
    </CardHeader>
    <CardContent class="grid grid-cols-1 gap-4">
      <Tabs v-model="mode">
        <TabsList aria-label="Scope">
          <TabsTrigger v-for="(label, key) in modes" :key="key" :value="key" :disabled="busy">{{ label }}</TabsTrigger>
        </TabsList>
      </Tabs>
      <div v-if="mode === 'group'" class="flex flex-wrap items-center justify-between gap-3">
        <FieldContent class="basis-48">
          <FieldTitle>Automatic routing</FieldTitle>
          <FieldDescription>Create an AUTO group from this subscription and test on demand every 5 minutes. Changing this reloads the configuration.</FieldDescription>
        </FieldContent>
        <Switch
          aria-label="Automatic routing"
          :model-value="client.features.automatic"
          :disabled="busy || (!client.activeProfile && !client.features.automatic)"
          @update:model-value="toggle"
        />
      </div>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <NativeSelect
          class="max-w-60"
          v-if="mode === 'provider'"
          v-model="provider"
          aria-label="Providers"
          :disabled="busy"
          @update:model-value="run(load)"
        >
          <NativeSelectOption v-for="(_, key) in providers" :key="key" :value="key">{{ key }}</NativeSelectOption>
        </NativeSelect>
        <NativeSelect
          v-if="names.length"
          v-model="name"
          class="max-w-60"
          aria-label="View details"
          :disabled="busy"
          @update:model-value="run(detail)"
        >
          <NativeSelectOption v-for="n in names" :key="n">{{ n }}</NativeSelectOption>
        </NativeSelect>
        <FieldDescription v-else-if="!pending">No items available</FieldDescription>
        <Button
          v-if="mode === 'provider' && providers[provider]?.vehicleType === 'File'"
          size="sm"
          variant="outline"
          :disabled="busy"
          @click="reloadProvider"
        >
          Reload provider
        </Button>
        <Button size="sm" :disabled="busy || !name" @click="test">
          <Gauge />
          {{ mode === "provider" ? "Check provider" : mode === "group" ? "Test group" : "Test node" }}
        </Button>
      </div>
      <div v-if="info" class="flex flex-wrap items-center justify-between gap-3">
        <FieldContent class="basis-48">
          <FieldTitle>{{ info.name }}</FieldTitle>
          <FieldDescription>
            {{ info.type }} · <span v-if="info.alive === false" class="text-destructive">Unavailable</span><template v-else>available</template> · UDP {{ info.udp ? "supported" : "off" }}
          </FieldDescription>
        </FieldContent>
        <div v-if="info.now">
          <FieldDescription>{{ info.fixed ? "Pinned" : "Selected" }}</FieldDescription>
          {{ info.fixed || info.now }}
        </div>
        <div v-if="info.all">
          <FieldDescription>Members</FieldDescription>
          {{ info.all.length }}
        </div>
        <div v-if="info.history?.length">
          <FieldDescription>Last latency</FieldDescription>
          <LatencyBadge :delay="info.history[info.history.length - 1]?.delay ?? null" />
        </div>
      </div>
      <div v-if="automatic" class="flex flex-wrap items-center justify-between gap-3">
        <NativeSelect v-model="node" aria-label="Pin node" :disabled="busy" class="max-w-60">
          <NativeSelectOption v-for="n in info?.all" :key="n">{{ n }}</NativeSelectOption>
        </NativeSelect>
        <Button size="sm" variant="outline" :disabled="busy || !node" @click="pin(false)">Pin node</Button>
        <Button size="sm" variant="outline" :disabled="busy || !info?.fixed" @click="pin(true)">Unpin</Button>
      </div>
      <FieldError v-if="failed && !pending && feedback">{{ feedback }}</FieldError>
      <FieldDescription v-else-if="feedback || pending" role="status">{{ pending ? "Requesting…" : feedback }}</FieldDescription>
      <div v-for="[label, delay] in rows" :key="label" class="flex flex-wrap items-center justify-between gap-3">
        <span>{{ label }}</span>
        <LatencyBadge :delay="delay" />
      </div>
    </CardContent>
  </Card>
</template>
