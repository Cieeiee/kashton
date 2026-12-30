<script setup lang="ts">
import GfwListCard from "@/components/GfwListCard.vue";
import { formatCount } from "@/lib/utils";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { FieldDescription, FieldError } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { computed, ref, watch } from "vue";
import { useController, type RuleProvider } from "@/lib/controller";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const search = ref("");
const page = ref(1);
const pageSize = 100;
const policy = ref("");
const scope = ref("");
const subRules = computed(() => (client.running ? (client.activeProfile?.subRules ?? {}) : {}));
const scopes = computed(() => Object.keys(subRules.value));
const imported = computed(() => (client.running ? (client.activeProfile?.ruleProviderNames ?? []) : []));
const local = computed(() => Object.entries(providers.value).filter(([name]) => /^direct-domains-*$/.test(name) && !imported.value.includes(name)));
const rules = computed(() => {
  if (!scope.value) return client.rules;
  return (subRules.value[scope.value] ?? []).map((line, index) => {
    // Split at the ends only. Nested logic conditions can contain commas.
    const fields = line.split(",").map((s) => s.trim());
    const type = fields.shift() ?? "";
    const flags = [];
    while (["no-resolve", "src"].includes(fields[fields.length - 1] ?? "")) flags.unshift(fields.pop());
    const policy = fields.pop() ?? "";
    return { index, type, policy, match: [...fields, ...flags].join(",") || "All other traffic", hits: 0, disabled: false };
  });
});
const policies = computed(() => [...new Set(rules.value.map((r) => r.policy))]);
watch(scopes, (names) => {
  if (!names.includes(scope.value)) scope.value = "";
});
watch(scope, () => {
  policy.value = "";
  search.value = "";
  page.value = 1;
});
watch(
  () => client.activeProfile?.id,
  () => {
    scope.value = "";
    policy.value = "";
    search.value = "";
  },
);
watch(policies, (values) => {
  if (!values.includes(policy.value)) policy.value = "";
});
const { api, run, pending, failed, feedback } = useController();
const providers = ref<Record<string, RuleProvider>>({});
const url = ref(client.features.directDomains);
watch(
  () => client.features.directDomains,
  (value) => {
    url.value = value;
  },
);
async function load() {
  providers.value = client.running
    ? (await api<{ providers: Record<string, RuleProvider> }>({ kind: "ruleProviders" })).providers
    : {};
}
watch([() => client.running, () => client.activeProfile?.id, () => client.activeProfile?.updatedAt, () => client.gfwList.legacy], () => run(load), {
  immediate: true,
});
function refreshSubscription() {
  run(async () => {
    if (!client.activeProfile || (await client.refreshProfiles(client.activeProfile)) === false) return false;
    await load();
  }, "Subscription and linked resources synced");
}
function save() {
  run(async () => {
    if (!(await client.configureFeatures({ directDomains: url.value.trim() }))) return false;
    await load();
  }, "Rule set saved");
}
function update(name: string) {
  run(async () => {
    await api({ kind: "updateRules", name });
    await load();
  }, "Rule set updated");
}
const visible = computed(() => {
  const term = search.value.trim().toLowerCase();
  return rules.value.filter(
    (rule) =>
      (!policy.value || rule.policy === policy.value) &&
      (!term || [rule.type, rule.match, rule.policy].some((value) => value.toLowerCase().includes(term))),
  );
});
const pages = computed(() => Math.max(1, Math.ceil(visible.value.length / pageSize)));
const rows = computed(() => visible.value.slice((page.value - 1) * pageSize, page.value * pageSize));
watch([search, policy], () => {
  page.value = 1;
});
watch(pages, (count) => {
  if (page.value > count) page.value = count;
});
</script>

<template>
  <section class="grid grid-cols-1 gap-4" aria-label="Routing rules">
    <GfwListCard />
    <div v-if="scopes.length || imported.length" class="flex flex-wrap items-center gap-3">
      <NativeSelect v-if="scopes.length" v-model="scope" aria-label="Rule scope" class="max-w-64">
        <NativeSelectOption value="">Main rules</NativeSelectOption>
        <NativeSelectOption v-for="name in scopes" :key="name" :value="name">Sub-rules · {{ name }}</NativeSelectOption>
      </NativeSelect>
      <Collapsible v-if="imported.length" class="min-w-0 grow basis-56 text-sm">
        <CollapsibleTrigger as-child>
          <Button variant="outline">Subscription rule sets · {{ imported.length }}</Button>
        </CollapsibleTrigger>
        <CollapsibleContent>
          <div v-for="name in imported" :key="name" class="mt-2 break-all">
            {{ name }} · {{ providers[name]?.behavior }} · {{ providers[name] ? formatCount(providers[name].ruleCount, "rule") : "—" }}
          </div>
        </CollapsibleContent>
      </Collapsible>
      <Button size="sm" variant="outline" class="ml-auto" :disabled="pending || client.busy" @click="refreshSubscription">
        {{ client.busy ? "Syncing…" : "Update subscription" }}
      </Button>
    </div>
    <FieldError v-if="failed && !pending && feedback">{{ feedback }}</FieldError>
    <FieldDescription v-else-if="feedback || pending" role="status">
      {{ pending ? "Syncing rule sets…" : feedback }}
    </FieldDescription>
    <div class="flex flex-wrap items-center gap-3">
      <FieldDescription>
        {{ !client.running ? "Stopped" : client.mode === "Rule" ? "First match wins" : client.mode + " mode ignores rules" }}
        · {{ formatCount(visible.length, "rule") }}
        <span v-if="client.activeProfile?.ruleCount">· {{ client.activeProfile.name }}</span>
      </FieldDescription>
      <NativeSelect v-if="client.activeProfile?.ruleCount" v-model="policy" aria-label="Filter by policy" class="max-w-48">
        <NativeSelectOption value="">All policies</NativeSelectOption>
        <NativeSelectOption v-for="name in policies" :key="name">{{ name }}</NativeSelectOption>
      </NativeSelect>
      <Label v-if="pages > 1" class="flex items-center gap-1">
        Page
        <NativeSelect v-model="page" aria-label="Rule page">
          <NativeSelectOption v-for="n in pages" :key="n" :value="n">{{ n }}</NativeSelectOption>
        </NativeSelect>
        / {{ pages }}
      </Label>
      <Input
        class="min-w-0 max-w-xs flex-1 basis-40"
        v-model="search"
        type="search"
        aria-label="Search rules"
        placeholder="Search rules or policies"
      />
    </div>
    <Card class="min-w-0">
      <CardContent>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Type</TableHead>
              <TableHead>Match</TableHead>
              <TableHead>Policy</TableHead>
              <template v-if="!scope">
                <TableHead>Hits</TableHead>
                <TableHead>Enabled</TableHead>
              </template>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow v-for="rule in rows" :key="rule.index">
              <TableCell>
                <Badge :variant="rule.disabled ? 'outline' : 'secondary'">{{ rule.type }}</Badge>
              </TableCell>
              <TableCell class="min-w-32 max-w-sm whitespace-normal wrap-anywhere">{{ rule.match }}</TableCell>
              <TableCell>{{ rule.policy }}</TableCell>
              <TableCell v-if="!scope">{{ rule.hits }}</TableCell>
              <TableCell v-if="!scope">
                <Switch
                  :aria-label="'Enabled ' + rule.match"
                  :model-value="!rule.disabled"
                  :disabled="client.busy || !client.running || pending"
                  @update:model-value="client.disableRule(rule.index, !rule.disabled)"
                />
              </TableCell>
            </TableRow>
          </TableBody>
        </Table>
        <p v-if="!visible.length" class="py-4 text-center">No matching rules</p>
      </CardContent>
    </Card>
    <FieldDescription v-if="scope">Sub-rules run in subscription order. Toggle the corresponding SUB-RULE entry in the main rules to enable or disable a group.</FieldDescription>
    <FieldDescription v-else>
      Changes last until you reload the configuration or restart the core.
      <Button variant="link" :disabled="client.busy || !client.running" @click="client.reload()">Refresh hits</Button>
    </FieldDescription>
    <Card>
      <CardHeader><CardTitle>Direct domain rule set</CardTitle></CardHeader>
      <CardContent class="grid gap-3">
        <FieldDescription>Use a trusted YAML domain list. Matching traffic bypasses the proxy. Clear the URL and save to remove the rule set.</FieldDescription>
        <form class="flex flex-wrap gap-2" @submit.prevent="save">
          <Input
            v-model="url"
            type="url"
            aria-label="Rule set URL"
            placeholder="https://example.com/domains.yaml"
            class="min-w-0 flex-1 basis-48"
            :disabled="pending || client.busy"
          />
          <Button size="sm" :disabled="pending || client.busy || url.trim() === client.features.directDomains">
            Save rule set
          </Button>
        </form>
        <div v-for="[name, provider] in local" :key="name" class="flex flex-wrap items-center justify-between gap-2">
          <span>{{ name }} · {{ provider.behavior }} · {{ formatCount(provider.ruleCount, "rule") }}</span>
          <Button
            size="sm"
            variant="outline"
            :disabled="pending || client.busy || !client.running"
            @click="update(String(name))"
          >
            Update rule set
          </Button>
        </div>
      </CardContent>
    </Card>
  </section>
</template>
