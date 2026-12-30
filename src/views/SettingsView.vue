<script setup lang="ts">
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
  FieldSeparator,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { Check, Globe2, Network, RotateCcw, ScrollText } from "@lucide/vue";
import NetworkRepair from "@/components/NetworkRepair.vue";
import AppUpdates from "@/components/AppUpdates.vue";
import DesktopSettings from "@/components/DesktopSettings.vue";
import TunSettings from "@/components/TunSettings.vue";
import { defaults, logLevels, ports, sameSettings, validateSettings } from "@/lib/settings";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const route = useRoute();
const router = useRouter();
const sections = ["General", "TUN", "System tray", "Network repair", "Updates"];
const section = ref(client.recovery.pending ? "Network repair" : sections[0]);
watch(() => route.query.tab, tab => {
  if (tab === "updates") section.value = "Updates";
  else if (section.value === "Updates") section.value = "General";
}, { immediate: true });
watch(section, name => {
  if ((name === "Updates") !== (route.query.tab === "updates")) {
    void router.replace({ query: { ...route.query, tab: name === "Updates" ? "updates" : undefined } });
  }
});
const draft = ref({ ...client.settings });
const saving = ref(false);
const feedback = ref("");
const invalid = computed(
  () =>
    validateSettings(draft.value) ??
    (client.tun && (draft.value.mixedPort !== client.settings.mixedPort || draft.value.ipv6 !== client.settings.ipv6)
      ? { key: "tun", message: "Turn off TUN before changing the mixed port or IPv6 setting" }
      : undefined),
);
const dirty = computed(() => !sameSettings(draft.value, client.settings));
const disabled = computed(() => client.busy || saving.value);

watch(
  () => client.settings,
  (settings) => {
    draft.value = { ...settings };
  },
);
watch(
  draft,
  () => {
    feedback.value = "";
  },
  { deep: true, flush: "sync" },
);

async function save() {
  if (disabled.value || invalid.value || !dirty.value) return;
  saving.value = true;
  try {
    if (await client.saveSettings({ ...draft.value })) {
      feedback.value = !client.desktop ? "Saved in this browser" : client.running ? "Settings applied" : "Saved. Changes apply at the next core startup.";
    } else if (!client.desktop) {
      feedback.value = "Unable to save. Check browser storage permissions.";
    }
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <Tabs v-model="section" class="overflow-x-auto">
    <TabsList aria-label="Settings categories">
      <TabsTrigger v-for="name in sections" :key="name" :value="name" :aria-label="name">
        <span class="sm:hidden">{{ name === "System tray" ? "Tray" : name === "Network repair" ? "Repair" : name }}</span>
        <span class="hidden sm:inline">{{ name }}</span>
      </TabsTrigger>
    </TabsList>
  </Tabs>
  <NetworkRepair v-if="section === 'Network repair'" />
  <AppUpdates v-if="section === 'Updates'" />
  <DesktopSettings v-if="section === 'System tray'" />
  <TunSettings v-show="section === 'TUN'" />
  <form v-show="section === 'General'" class="grid grid-cols-1 gap-4" aria-label="Core settings" novalidate @submit.prevent="save">
    <Card aria-labelledby="ports-title">
      <CardHeader>
        <CardTitle id="ports-title" class="flex items-center gap-2">
          <Network />
          Proxy ports
        </CardTitle>
        <CardDescription>Local only · 127.0.0.1</CardDescription>
      </CardHeader>
      <CardContent class="grid grid-cols-1 gap-4">
        <div class="grid gap-4 lg:grid-cols-3">
          <Field v-for="field in ports" :key="field.key">
            <FieldLabel :for="field.key">{{ field.label }}</FieldLabel>
            <Input
              :id="field.key"
              v-model.number="draft[field.key]"
              type="number"
              inputmode="numeric"
              step="1"
              :min="field.key === 'mixedPort' ? 1 : 0"
              max="65535"
              required
              :disabled="disabled || (client.tun && field.key === 'mixedPort')"
              :aria-label="field.label"
              :aria-invalid="invalid?.key === field.key"
              :aria-describedby="invalid?.key === field.key ? 'invalid-port' : field.key + '-hint'"
            />
            <FieldDescription :id="field.key + '-hint'">{{ field.hint }}</FieldDescription>
          </Field>
        </div>
        <FieldError v-if="invalid" id="invalid-port">{{ invalid.message }}</FieldError>
        <FieldDescription v-else-if="client.tun">Turn off TUN to edit the mixed port and IPv6.</FieldDescription>
        <FieldDescription v-else-if="client.desktop && client.systemProxy && draft.mixedPort !== client.settings.mixedPort">
          Saving will also change the system proxy to 127.0.0.1:{{ draft.mixedPort }}.
        </FieldDescription>
      </CardContent>
    </Card>
    <Card aria-label="Network and logs">
      <CardContent>
        <FieldGroup>
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel for="ipv6">
                <Globe2 />
                IPv6
              </FieldLabel>
              <FieldDescription id="ipv6-hint">Allow the core to resolve and use IPv6 addresses.</FieldDescription>
            </FieldContent>
            <Switch id="ipv6" v-model="draft.ipv6" aria-describedby="ipv6-hint" :disabled="disabled || client.tun" />
          </Field>
          <FieldSeparator />
          <Field orientation="responsive">
            <FieldContent>
              <FieldLabel for="log-level">
                <ScrollText />
                Log level
              </FieldLabel>
              <FieldDescription id="log-hint">Controls core output without affecting client logs.</FieldDescription>
            </FieldContent>
            <NativeSelect id="log-level" v-model="draft.logLevel" :disabled="disabled" aria-describedby="log-hint">
              <NativeSelectOption v-for="(label, value) in logLevels" :key="value" :value="value">
                {{ label }}
              </NativeSelectOption>
            </NativeSelect>
          </Field>
        </FieldGroup>
      </CardContent>
    </Card>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <Button
        type="button"
        variant="ghost"
        size="sm"
        :disabled="disabled || sameSettings(draft, defaults)"
        @click="draft = { ...defaults }"
      >
        <RotateCcw />
        Reset defaults
      </Button>
      <FieldDescription role="status">
        {{ feedback || (dirty ? "Unsaved changes" : !client.desktop ? "Saved only in this browser" : "") }}
      </FieldDescription>
      <div class="flex gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          :disabled="disabled || !dirty"
          @click="draft = { ...client.settings }"
        >
          Discard
        </Button>
        <Button type="submit" size="sm" :disabled="disabled || !dirty || !!invalid">
          <Check />
          {{ saving ? "Saving…" : "Save settings" }}
        </Button>
      </div>
    </div>
  </form>
</template>
