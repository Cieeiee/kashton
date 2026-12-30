<script setup lang="ts">
import { onMounted, ref } from "vue";
import { ArrowDownToLine, Check, RefreshCw, ShieldCheck } from "@lucide/vue";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Field, FieldContent, FieldDescription, FieldError, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { Switch } from "@/components/ui/switch";
import ConfirmAction from "@/components/ConfirmAction.vue";
import { useUpdatesStore } from "@/stores/updates";
import { useClientStore } from "@/stores/client";

const updates = useUpdatesStore();
const client = useClientStore();
const token = ref("");
const confirm = ref<InstanceType<typeof ConfirmAction>>();
const size = (bytes: number) => (bytes / 1048576).toFixed(1) + " MiB";

onMounted(() => { void updates.access(); });

function saveToken() {
  if (!token.value.trim()) return;
  void updates.access(token.value.trim());
  token.value = "";
}
</script>

<template>
  <section class="grid min-w-0 grid-cols-1 gap-4" aria-label="Kashton updates">
    <Card>
      <CardHeader>
        <CardTitle>Kashton {{ updates.current ? "v" + updates.current : "" }}</CardTitle>
        <CardDescription v-if="!updates.desktop">Demo mode simulates an update without accessing GitHub or installing software.</CardDescription>
        <CardDescription v-else>Stable releases from GitHub · Cieeiee/kashton</CardDescription>
      </CardHeader>
      <CardContent class="grid gap-4">
        <Field orientation="horizontal">
          <FieldContent>
            <FieldLabel for="auto-update">Check for updates automatically</FieldLabel>
            <FieldDescription>Check on startup and every six hours. You decide when to download and install.</FieldDescription>
          </FieldContent>
          <Switch id="auto-update" :model-value="updates.automatic" @update:model-value="updates.setAutomatic" />
        </Field>
        <div class="flex flex-wrap items-center gap-3">
          <Button variant="outline" :disabled="updates.busy || updates.ready" @click="updates.check">
            <RefreshCw /> {{ updates.phase === "checking" ? "Checking…" : "Check for updates" }}
          </Button>
          <FieldDescription v-if="updates.checked">Last checked {{ updates.checked }}</FieldDescription>
        </div>
        <FieldError v-if="updates.error" role="alert">{{ updates.error }}</FieldError>
      </CardContent>
    </Card>

    <Card v-if="updates.release">
      <CardHeader>
        <CardTitle role="status">{{ updates.available ? "Update available · v" + updates.release.version : "You're up to date" }}</CardTitle>
        <CardDescription v-if="updates.release.published">
          Published {{ new Date(updates.release.published).toLocaleDateString("en-US", { dateStyle: "long" }) }}
        </CardDescription>
      </CardHeader>
      <CardContent class="grid min-w-0 grid-cols-1 gap-4">
        <div class="grid gap-2">
          <h3 class="text-sm font-medium">Release notes · v{{ updates.release.version }}</h3>
          <div class="max-h-64 overflow-auto text-sm whitespace-pre-wrap wrap-anywhere">{{ updates.release.notes || "No release notes were provided." }}</div>
        </div>
        <template v-if="updates.available">
          <FieldDescription v-if="!updates.release.size">This release has no signed update for your platform. A newer signed release is required.</FieldDescription>
          <div v-else-if="updates.phase === 'downloading'" class="grid gap-2" role="status">
            <Progress aria-label="Update download" :model-value="updates.percent" />
            <FieldDescription>{{ updates.percent === 100 ? "Verifying signature…" : size(updates.received) + " / " + size(updates.release.size) + " · " + updates.percent + "%" }}</FieldDescription>
          </div>
          <div v-else-if="updates.ready" class="flex flex-wrap items-center gap-3">
            <Button :disabled="updates.busy || client.busy || client.recovery.pending" @click="confirm?.open()">
              <Check /> {{ updates.phase === "installing" ? "Installing…" : "Install and restart" }}
            </Button>
            <FieldDescription>{{ client.recovery.pending ? "Repair the network before installing." : updates.desktop ? "Signature verified. Ready to install." : "Demo download complete." }}</FieldDescription>
          </div>
          <Button v-else class="justify-self-start" :disabled="updates.busy" @click="updates.download">
            <ArrowDownToLine /> Download update · {{ size(updates.release.size) }}
          </Button>
        </template>
      </CardContent>
    </Card>

    <Card v-if="updates.desktop">
      <CardHeader>
        <CardTitle class="flex items-center gap-2"><ShieldCheck /> GitHub access</CardTitle>
        <CardDescription>For private releases, use a fine-grained token with read-only Contents access to Cieeiee/kashton. It stays in your system credential store.</CardDescription>
      </CardHeader>
      <CardContent>
        <form class="grid gap-3" @submit.prevent="saveToken">
          <FieldLabel for="release-token">{{ updates.hasToken ? "Replace saved token" : "Personal access token" }}</FieldLabel>
          <Input id="release-token" v-model="token" type="password" autocomplete="off" spellcheck="false" maxlength="512" placeholder="GitHub token" />
          <div class="flex flex-wrap gap-2">
            <Button type="submit" :disabled="updates.busy || !token.trim()">Save token</Button>
            <Button v-if="updates.hasToken" type="button" variant="outline" :disabled="updates.busy" @click="updates.access('')">Remove token</Button>
          </div>
        </form>
      </CardContent>
    </Card>

    <ConfirmAction ref="confirm" title="Install Kashton update?" action="Install and restart" @confirm="updates.install">
      <template v-if="updates.desktop">Kashton will stop the core, turn off TUN, restore the system proxy and restart with v{{ updates.release?.version }}. Active connections will close. Your subscriptions and settings will be kept.</template>
      <template v-else>This preview will simulate installation. No files or system settings will change.</template>
    </ConfirmAction>
  </section>
</template>
