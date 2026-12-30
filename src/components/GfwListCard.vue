<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { FieldDescription, FieldError } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { policyNames } from "@/lib/gfwlist";
import { formatCount } from "@/lib/utils";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const source = computed(() => client.gfwList);
const saved = computed(() => source.value.settings);
const draft = ref({ ...saved.value });
const open = ref(false);
const saving = ref(false);
const pending = computed(() => saving.value || source.value.updating);
const busy = computed(() => pending.value || client.busy);
const locked = computed(() => busy.value || !client.running);
const names = computed(() => policyNames(client.groups, client.features.automatic && !!client.activeProfile));
const missing = computed(() => draft.value.group && !names.value.includes(draft.value.group));
const dirty = computed(() => draft.value.group !== saved.value.group ||
  draft.value.intervalHours !== saved.value.intervalHours || draft.value.url.trim() !== saved.value.url);
const updated = computed(() => new Date(source.value.updatedAt * 1000).toLocaleString("en-US", {
  month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
}));

// A tray or background refresh can replace the status while a URL is being edited.
watch([() => saved.value.group, () => saved.value.intervalHours, () => saved.value.url, () => saved.value.enabled],
  () => { draft.value = { ...saved.value }; });
watch(open, expanded => {
  if (!expanded) draft.value = { ...saved.value };
});

async function save(enabled: boolean, refresh = false) {
  const settings = enabled ? { ...draft.value, enabled, url: draft.value.url.trim() } : { ...saved.value, enabled };
  saving.value = true;
  try {
    if (await client.updateGfwList(settings, refresh)) open.value = false;
    else open.value = true;
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <Card>
    <CardContent>
      <Collapsible v-model:open="open" class="grid gap-3">
        <div class="flex flex-wrap items-center gap-3">
          <Label>
            <Switch
              aria-label="Enable GFWList"
              :model-value="saved.enabled"
              :disabled="busy || (!saved.enabled && (!client.running || !draft.url.trim()))"
              @update:model-value="save($event)"
            />
            GFWList
          </Label>
          <FieldDescription v-if="pending" role="status">Updating…</FieldDescription>
          <FieldDescription v-else-if="saved.enabled && client.running && source.count">
            {{ formatCount(source.count, "domain") }} → {{ source.effectiveGroup }} · Updated {{ updated }}
          </FieldDescription>
          <FieldDescription v-else-if="!client.running">Start the core to update GFWList.</FieldDescription>
          <FieldDescription v-else-if="saved.enabled">Waiting for first update</FieldDescription>
          <FieldDescription v-else>Route listed domains through a policy group.</FieldDescription>
          <div class="ml-auto flex items-center gap-2">
            <Button v-if="saved.enabled" variant="outline" size="sm" :disabled="locked || dirty" @click="save(true, true)">
              Update now
            </Button>
            <CollapsibleTrigger as-child>
              <Button variant="outline" size="sm">{{ open ? "Close" : "Configure" }}</Button>
            </CollapsibleTrigger>
          </div>
        </div>
        <FieldError v-if="source.error && !pending">{{ source.error }}</FieldError>
        <FieldDescription v-if="source.legacy">
          GFWList was found in Direct domain rule set. Enabling it here moves that URL after a successful update.
        </FieldDescription>
        <FieldDescription v-if="saved.enabled && saved.group && source.effectiveGroup && saved.group !== source.effectiveGroup && client.running">
          {{ saved.group }} is unavailable. Using {{ source.effectiveGroup }} until the group returns.
        </FieldDescription>
        <CollapsibleContent>
          <form class="grid gap-3" @submit.prevent="save(true)">
            <div class="flex flex-wrap items-end gap-3">
              <Label class="grid min-w-0 flex-1 basis-48 gap-2">
                Policy group
                <NativeSelect v-model="draft.group" class="w-full" :disabled="locked">
                  <NativeSelectOption value="">Primary · {{ names[0] }}</NativeSelectOption>
                  <NativeSelectOption v-if="missing" :value="draft.group">{{ draft.group }} (unavailable)</NativeSelectOption>
                  <NativeSelectOption v-for="name in names" :key="name" :value="name">{{ name }}</NativeSelectOption>
                </NativeSelect>
              </Label>
              <Label class="grid gap-2">
                Update every
                <NativeSelect v-model="draft.intervalHours" :disabled="locked">
                  <NativeSelectOption v-for="hours in [1, 6, 12, 24, 72]" :key="hours" :value="hours">
                    {{ formatCount(hours, "hour") }}
                  </NativeSelectOption>
                </NativeSelect>
              </Label>
            </div>
            <Label class="grid gap-2">
              Source URL
              <Input v-model="draft.url" type="url" required :disabled="locked" />
            </Label>
            <FieldDescription>
              Direct and earlier subscription rules take priority. GFWList runs before the first GEOIP CN direct or MATCH rule.
              Exceptions continue to the next rule.
            </FieldDescription>
            <FieldDescription v-if="source.count">
              {{ formatCount(source.exceptions, "exception") }} · {{ source.skipped }} unsupported entries skipped
            </FieldDescription>
            <div class="flex justify-end gap-2">
              <Button v-if="dirty" type="button" variant="ghost" size="sm" :disabled="locked" @click="draft = { ...saved }">
                Reset
              </Button>
              <Button size="sm" :disabled="locked || !draft.url.trim() || (saved.enabled && !dirty)">
                {{ saved.enabled ? "Save changes" : "Enable GFWList" }}
              </Button>
            </div>
          </form>
        </CollapsibleContent>
      </Collapsible>
    </CardContent>
  </Card>
</template>
