<script setup lang="ts">
import { formatCount } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { FieldContent, FieldDescription, FieldError, FieldTitle } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { computed, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { Activity, Database, Globe2, HardDrive, Search, Settings2, Terminal } from "@lucide/vue";
import ConfirmAction from "@/components/ConfirmAction.vue";
import ProxyInspector from "@/components/ProxyInspector.vue";
import { useController, type Maintenance } from "@/lib/controller";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const tabs = { network: "Network", groups: "Proxy details", storage: "Storage", maintenance: "Maintenance", debug: "Debug" };
const tab = ref<keyof typeof tabs>(useRoute().query.tab === "groups" ? "groups" : "network");
const { api, pending, feedback, failed, run } = useController();
const busy = computed(() => pending.value || client.busy);
const offline = computed(() => busy.value || !client.running);
const domain = ref("");
const record = ref("A");
const types = ["A", "AAAA", "CNAME", "MX", "TXT", "NS", "SRV", "SOA", "PTR", "HTTPS", "CAA"];
const answer = ref("");
const key = ref("");
const data = ref("");
const bytes = computed(() => new TextEncoder().encode(data.value).length);
const alpha = ref(false);
const force = ref(false);
const report = ref("");
const confirm = ref<InstanceType<typeof ConfirmAction>>();
const decision = ref({ title: "", description: "", work: async (): Promise<unknown> => undefined });

watch([tab, () => client.running], () => {
  feedback.value = "";
  report.value = "";
  answer.value = "";
});
watch([domain, record], () => {
  answer.value = "";
});
watch(key, () => {
  feedback.value = "";
});

function ask(title: string, description: string, work: () => Promise<unknown>) {
  decision.value = { title, description, work };
  confirm.value?.open();
}
function maintain(kind: Maintenance, title: string, description: string) {
  ask(title, description, () => api({ kind }));
}
function lifecycle(kind: "restart" | "upgrade" | "restoreBundled", title: string, description: string) {
  ask(title, description + (client.tun ? " This turns off TUN. You can re-enable it afterward." : ""), async () => {
    if (client.desktop) return client.maintenance(kind, alpha.value, force.value);
    if (kind === "restart") {
      client.toggleRunning();
      client.toggleRunning();
    }
  });
}
function lookup() {
  run(async () => {
    answer.value = "";
    const result = await api({ kind: "dns", name: domain.value.trim(), record: record.value });
    answer.value = JSON.stringify(result, null, 2);
  });
}
function read() {
  run(async () => {
    data.value = await api<string>({ kind: "read", key: key.value });
  }, "Read complete. Missing keys return null.");
}
function save() {
  ask("Write value", "Overwrite the current value of “" + key.value + "”.", async () => {
    try {
      JSON.parse(data.value);
    } catch {
      throw new Error("Enter valid JSON");
    }
    await api({ kind: "save", key: key.value, data: data.value });
  });
}
function remove() {
  ask("Delete value", "Permanently delete the key “" + key.value + "” and its value.", async () => {
    await api({ kind: "delete", key: key.value });
    data.value = "";
  });
}
function download(type: "heap" | "allocs") {
  run(async () => {
    report.value = "";
    report.value = "Saved to " + (await api<string>({ kind: "export", report: type }));
  });
}
function profile(type: "index" | "heap" | "allocs") {
  run(async () => {
    report.value = "";
    report.value = await api<string>({ kind: "profile", report: type });
  });
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4">
    <Tabs v-model="tab" class="overflow-x-auto">
      <TabsList aria-label="Tool categories">
        <TabsTrigger v-for="(label, id) in tabs" :key="id" :value="id" :disabled="busy">{{ label }}</TabsTrigger>
      </TabsList>
    </Tabs>
    <FieldDescription v-if="!client.running">The core is stopped. Start it to use these tools.</FieldDescription>
    <FieldError v-if="failed && !pending && feedback">{{ feedback }}</FieldError>
    <FieldDescription v-else-if="feedback || pending" role="status">
      {{ pending ? "Working…" : feedback }}
    </FieldDescription>

    <template v-if="tab === 'network'">
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <Globe2 />
            DNS lookup
          </CardTitle>
        </CardHeader>
        <CardContent class="grid grid-cols-1 gap-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <FieldContent class="basis-48">
              <FieldTitle>Built-in DNS</FieldTitle>
              <FieldDescription>Resolve domains using system DNS without opening a listening port. Changing this saves and reloads the configuration.</FieldDescription>
            </FieldContent>
            <Switch
              aria-label="Built-in DNS"
              :model-value="client.features.dns"
              :disabled="busy"
              @update:model-value="client.configureFeatures({ dns: !client.features.dns })"
            />
          </div>
          <form class="flex flex-wrap items-center justify-between gap-3" @submit.prevent="lookup">
            <Input
              v-model="domain"
              class="grow basis-32"
              required
              aria-label="Domain name"
              placeholder="example.com"
              :disabled="offline"
            />
            <NativeSelect v-model="record" aria-label="Record type" :disabled="offline">
              <NativeSelectOption v-for="t in types" :key="t">{{ t }}</NativeSelectOption>
            </NativeSelect>
            <Button size="sm" :disabled="offline || !domain.trim() || !client.features.dns">
              <Search />
              Look up
            </Button>
          </form>
          <FieldDescription v-if="!client.features.dns">Enable built-in DNS before running a lookup.</FieldDescription>
          <Textarea v-else-if="answer" :model-value="answer" readonly rows="10" aria-label="Output" />
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <Database />
            Resolver cache
          </CardTitle>
        </CardHeader>
        <CardContent class="grid grid-cols-1 gap-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <FieldContent class="basis-48">
              <FieldTitle>DNS cache</FieldTitle>
              <FieldDescription>Resolve domains again on the next request.</FieldDescription>
            </FieldContent>
            <Button
              size="sm"
              variant="outline"
              :disabled="offline"
              @click="maintain('flushDns', 'Clear DNS cache', 'Remove cached DNS results from the core.')"
            >
              Clear DNS
            </Button>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-3">
            <FieldContent class="basis-48">
              <FieldTitle>Fake IP mappings</FieldTitle>
              <FieldDescription>Remove mappings between virtual IP addresses and domains.</FieldDescription>
            </FieldContent>
            <Button
              size="sm"
              variant="outline"
              :disabled="offline"
              @click="maintain('flushFakeIp', 'Clear fake IPs', 'Existing mappings will expire. Apps that use them may need to reconnect.')"
            >
              Clear fake IPs
            </Button>
          </div>
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <Activity />
            Live monitoring
          </CardTitle>
        </CardHeader>
        <CardContent class="grid grid-cols-1 gap-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <FieldContent class="basis-48">
              <FieldTitle>Transport</FieldTitle>
              <FieldDescription>Used for logs, traffic, memory and connections during this session.</FieldDescription>
            </FieldContent>
            <Tabs :model-value="client.ws ? 'ws' : 'http'" @update:model-value="client.transport($event === 'ws')">
              <TabsList aria-label="Transport">
                <TabsTrigger value="http" :disabled="offline">HTTP</TabsTrigger>
                <TabsTrigger value="ws" :disabled="offline">WebSocket</TabsTrigger>
              </TabsList>
            </Tabs>
          </div>
        </CardContent>
      </Card>
    </template>

    <ProxyInspector v-else-if="tab === 'groups'" />

    <Card v-else-if="tab === 'storage'">
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          <HardDrive />
          Core key-value store
        </CardTitle>
      </CardHeader>
      <CardContent class="grid grid-cols-1 gap-4">
        <FieldDescription>Read or write JSON values up to 1 MiB per key. Do not store passwords or subscription tokens here.</FieldDescription>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <Input v-model="key" aria-label="Key" placeholder="Key" class="grow basis-40" :disabled="offline" />
          <Button size="sm" variant="outline" :disabled="offline || !key" @click="read">Read</Button>
        </div>
        <Textarea
          rows="8"
          v-model="data"
          aria-label="JSON value"
          spellcheck="false"
          placeholder='{ "enabled": true }'
          :disabled="offline"
        />
        <div class="flex flex-wrap items-center justify-between gap-3">
          <FieldError v-if="bytes > 1048576">{{ formatCount(bytes, "byte") }}, over the 1 MiB limit</FieldError>
          <FieldDescription v-else class="grow">{{ formatCount(bytes, "byte") }}</FieldDescription>
          <Button size="sm" variant="outline" :disabled="offline || !key" @click="remove">Delete</Button>
          <Button size="sm" :disabled="offline || !key || !bytes || bytes > 1048576" @click="save">Write</Button>
        </div>
      </CardContent>
    </Card>

    <template v-else-if="tab === 'maintenance'">
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <Settings2 />
            Core maintenance
          </CardTitle>
        </CardHeader>
        <CardContent class="grid grid-cols-1 gap-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <FieldContent class="basis-48">
              <FieldTitle>Mihomo {{ client.desktop ? client.version : "Demo" }}</FieldTitle>
              <FieldDescription>{{ client.custom ? "Local upgrade" : "Bundled core" }}</FieldDescription>
            </FieldContent>
            <Button
              size="sm"
              variant="outline"
              :disabled="offline"
              @click="lifecycle('restart', 'Restart core', 'Active connections will close and the core will reload the saved configuration.')"
            >
              Restart core
            </Button>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-3">
            <Label>
              <Checkbox v-model="alpha" :disabled="busy" />
              Alpha channel
            </Label>
            <Label>
              <Checkbox v-model="force" :disabled="busy" />
              Force update
            </Label>
            <Button
              size="sm"
              :disabled="offline"
              @click="
                lifecycle(
                  'upgrade',
                  'Upgrade core',
                  'Download and run the ' +
                    (alpha ? 'alpha' : 'stable') +
                    ' build from Mihomo. This closes active connections. You can restore the bundled core later.',
                )
              "
            >
              Upgrade core
            </Button>
          </div>
          <div v-if="client.custom" class="flex flex-wrap items-center justify-between gap-3">
            <FieldDescription>Remove the local upgrade and turn off the system proxy.</FieldDescription>
            <Button
              size="sm"
              variant="outline"
              :disabled="busy"
              @click="lifecycle('restoreBundled', 'Restore core', 'Remove the local upgrade, turn off the system proxy and start the bundled core.')"
            >
              Restore core
            </Button>
          </div>
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <Database />
            Resource updates
          </CardTitle>
        </CardHeader>
        <CardContent class="grid grid-cols-1 gap-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <FieldContent class="basis-48">
              <FieldTitle>GEO database</FieldTitle>
              <FieldDescription>Both actions update the same geographic database. Choose either one.</FieldDescription>
            </FieldContent>
            <Button
              v-for="kind in ['geoConfig', 'geoUpgrade'] as const"
              :key="kind"
              size="sm"
              variant="outline"
              :disabled="offline"
              @click="maintain(kind, 'Update GEO', 'Download and replace the core’s geographic database.')"
            >
              {{ kind === "geoConfig" ? "Update via config" : "Upgrade resources" }}
            </Button>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-3">
            <FieldContent class="basis-48">
              <FieldTitle>Web dashboard</FieldTitle>
              <FieldDescription>Update the external Mihomo dashboard without changing Kashton.</FieldDescription>
            </FieldContent>
            <Button
              size="sm"
              variant="outline"
              :disabled="offline"
              @click="maintain('upgradeUi', 'Update dashboard', 'Download the dashboard from the configured source and replace local files.')"
            >
              Update dashboard
            </Button>
          </div>
        </CardContent>
      </Card>
    </template>

    <Card v-else>
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          <Terminal />
          Core diagnostics
        </CardTitle>
      </CardHeader>
      <CardContent class="grid grid-cols-1 gap-4">
        <FieldDescription>
          Set the log level to Debug and restart the core first. Diagnostic endpoints are local. Check reports for private file paths before sharing.
        </FieldDescription>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <strong>Free unused memory</strong>
          <Button
            size="sm"
            variant="outline"
            :disabled="offline"
            @click="maintain('gc', 'Run garbage collection', 'Core performance may drop briefly.')"
          >
            Run GC
          </Button>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <strong class="grow">pprof</strong>
          <Button size="sm" variant="outline" :disabled="offline" @click="profile('index')">Overview</Button>
          <Button size="sm" variant="outline" :disabled="offline" @click="profile('heap')">Heap</Button>
          <Button size="sm" variant="outline" :disabled="offline" @click="profile('allocs')">Allocations</Button>
        </div>
        <div v-if="client.desktop" class="flex flex-wrap items-center justify-between gap-3">
          <FieldDescription class="grow">Export raw reports to Downloads and open them with go tool pprof.</FieldDescription>
          <Button size="sm" variant="outline" :disabled="offline" @click="download('heap')">Export heap</Button>
          <Button size="sm" variant="outline" :disabled="offline" @click="download('allocs')">Export allocations</Button>
        </div>
        <Textarea v-if="report" :model-value="report" readonly rows="10" aria-label="Output" />
      </CardContent>
    </Card>
    <ConfirmAction
      ref="confirm"
      :title="decision.title + '?'"
      action="Confirm"
      @confirm="run(decision.work, decision.title + ' complete')"
    >
      {{ decision.description }}
    </ConfirmAction>
  </div>
</template>
