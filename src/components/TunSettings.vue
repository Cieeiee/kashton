<script setup lang="ts">
import { Button } from "@/components/ui/button";
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Field, FieldContent, FieldDescription, FieldError, FieldGroup, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { computed, ref, watch } from "vue";
import { Check, EthernetPort, RotateCcw, ShieldCheck } from "@lucide/vue";
import { sameTun, stacks, tunDefaults, validateTun } from "@/lib/tun";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const state = computed(() => client.tunState);
const draft = ref({ ...state.value.settings });
const feedback = ref("");
const invalid = computed(() => validateTun(draft.value, state.value.platform));
const dirty = computed(() => !sameTun(draft.value, state.value.settings));
const locked = computed(() => client.busy || client.tun || !state.value.supported);
const mac = computed(() => state.value.platform === "macos");
const permission = computed(() => {
  if (!client.desktop)
    return client.tun ? "Demo · " + state.value.device + " → " + state.value.outbound : "Switches and settings are simulated. Your system network is unchanged.";
  if (!state.value.supported) return "TUN is unavailable on this platform.";
  if (client.recovery.pending) return "Finish the previous recovery in Network repair first.";
  if (client.authorizing) return "Approve the system prompt to set up the virtual adapter…";
  if (client.tun) return "Authorized · " + state.value.device + " → " + state.value.outbound + ". Turn off TUN before editing settings.";
  if (state.value.elevated) return "Kashton has administrator access. Turning off TUN releases the virtual adapter.";
  return (mac.value ? "macOS will ask for administrator access." : "Windows will ask for administrator access via UAC.") + " The authorization expires when TUN is turned off.";
});
const options = [
  { key: "autoRoute", label: "Auto route", hint: "Route system traffic through the virtual adapter. If disabled, configure routes manually." },
  { key: "bypassLan", label: "Bypass LAN", hint: "Exclude private IPv4 ranges and local IPv6 addresses in fc00::/7 from automatic routing." },
  { key: "strictRoute", label: "Strict routing", hint: "Apply stricter routing. This may affect virtual machines and apps using multiple network interfaces on Windows." },
  { key: "dnsHijack", label: "DNS hijacking", hint: "Forward TCP and UDP requests on port 53 entering TUN to the selected DNS server." },
] as const;

watch(
  () => state.value.settings,
  (next, old) => {
    if (!sameTun(next, old)) draft.value = { ...next };
  },
);
watch(
  draft,
  () => {
    feedback.value = "";
  },
  { deep: true, flush: "sync" },
);

function toggle(key: (typeof options)[number]["key"]) {
  draft.value[key] = !draft.value[key];
  if (!draft.value.autoRoute) draft.value.strictRoute = false;
}
async function save() {
  if (locked.value || invalid.value || !dirty.value) return;
  if (await client.saveTun({ ...draft.value })) feedback.value = "Saved. Changes apply the next time you enable TUN.";
  else if (!client.desktop) feedback.value = "Unable to save. Check browser storage permissions.";
}
</script>

<template>
  <form class="grid grid-cols-1 gap-4" aria-label="TUN adapter settings" novalidate @submit.prevent="save">
    <Card>
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          <ShieldCheck />
          TUN mode
        </CardTitle>
        <CardDescription role="status">{{ permission }}</CardDescription>
        <CardDescription v-if="!client.running">Start the core first.</CardDescription>
        <CardDescription v-else-if="dirty && !client.tun">Save or discard your changes before enabling TUN.</CardDescription>
        <CardAction>
          <Switch
            aria-label="Enable TUN"
            :model-value="client.tun"
            :disabled="client.busy || client.recovery.pending || !client.running || !state.supported || (dirty && !client.tun)"
            @update:model-value="client.toggleProxy('tun')"
          />
        </CardAction>
      </CardHeader>
    </Card>
    <Card>
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          <EthernetPort />
          Virtual adapter
        </CardTitle>
        <CardDescription>
          {{
            mac ? "Leave the device name blank or enter utun followed by a number." : "Leave the device name blank or use letters, numbers, hyphens and underscores."
          }} Leave the outbound interface blank for automatic detection. MTU range: 1280–9000.
        </CardDescription>
      </CardHeader>
      <CardContent>
        <FieldGroup>
          <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <Field>
              <FieldLabel for="tun-device">Device name</FieldLabel>
              <Input
                id="tun-device"
                v-model.trim="draft.device"
                :disabled="locked"
                maxlength="32"
                :placeholder="mac ? 'Auto (utun)' : 'MihomoDesktop'"
              />
            </Field>
            <Field>
              <FieldLabel for="tun-outbound">Outbound interface</FieldLabel>
              <Input id="tun-outbound" v-model.trim="draft.outbound" :disabled="locked" placeholder="Auto detect" />
            </Field>
            <Field>
              <FieldLabel for="tun-stack">Network stack</FieldLabel>
              <NativeSelect id="tun-stack" v-model="draft.stack" :disabled="locked">
                <NativeSelectOption v-for="(name, value) in stacks" :key="value" :value="value">{{ name }}</NativeSelectOption>
              </NativeSelect>
            </Field>
            <Field>
              <FieldLabel for="tun-mtu">MTU</FieldLabel>
              <Input id="tun-mtu" v-model.number="draft.mtu" type="number" min="1280" max="9000" step="1" :disabled="locked" />
            </Field>
          </div>
          <Field v-for="option in options" :key="option.key" orientation="horizontal">
            <FieldContent>
              <FieldLabel :for="option.key">{{ option.label }}</FieldLabel>
              <FieldDescription>{{ option.hint }}</FieldDescription>
            </FieldContent>
            <Switch
              :id="option.key"
              :disabled="locked || (!draft.autoRoute && (option.key === 'strictRoute' || option.key === 'bypassLan'))"
              :model-value="draft[option.key] && (option.key !== 'bypassLan' || draft.autoRoute)"
              @update:model-value="toggle(option.key)"
            />
          </Field>
          <Field v-if="draft.dnsHijack">
            <FieldLabel for="tun-dns">Upstream DNS server (IPv4)</FieldLabel>
            <Input id="tun-dns" v-model.trim="draft.dnsServer" :disabled="locked" placeholder="1.1.1.1" />
          </Field>
          <FieldError v-if="invalid">{{ invalid }}</FieldError>
        </FieldGroup>
      </CardContent>
    </Card>
    <div class="flex flex-wrap items-center gap-2">
      <Button
        variant="ghost"
        size="sm"
        type="button"
        :disabled="locked || sameTun(draft, tunDefaults)"
        @click="draft = { ...tunDefaults }"
      >
        <RotateCcw />
        Reset defaults
      </Button>
      <span class="ml-auto" role="status">{{ feedback || (dirty ? "Unsaved changes" : "") }}</span>
      <Button size="sm" type="button" variant="outline" :disabled="locked || !dirty" @click="draft = { ...state.settings }">
        Discard
      </Button>
      <Button size="sm" type="submit" :disabled="locked || !dirty || !!invalid">
        <Check />
        Save adapter
      </Button>
    </div>
  </form>
</template>
