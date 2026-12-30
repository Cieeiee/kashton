<script setup lang="ts">
import { formatCount } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from "@/components/ui/card";
import { FieldError } from "@/components/ui/field";
import { Separator } from "@/components/ui/separator";
import { ref, watch } from "vue";
import { ShieldCheck, Wrench } from "@lucide/vue";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const repairing = ref(false);
const complete = ref(false);
watch(
  () => [client.running, client.tun, client.systemProxy, client.recovery.pending],
  () => {
    if (!repairing.value) complete.value = false;
  },
);
async function repair() {
  if (client.busy || repairing.value) return;
  repairing.value = true;
  try {
    complete.value = await client.repairNetwork();
  } finally {
    repairing.value = false;
  }
}
</script>

<template>
  <Card aria-label="Network repair">
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <ShieldCheck />
        Crash protection
      </CardTitle>
      <CardDescription>
        {{
          client.desktop
            ? "If Kashton exits unexpectedly, a helper tries to restore your network. Kashton checks for unfinished recovery again at startup."
            : "In preview mode, repair only affects the demo."
        }}
      </CardDescription>
    </CardHeader>
    <CardContent class="grid gap-3">
      <dl class="flex flex-wrap gap-6 text-sm">
        <div>
          <dt>Proxy core</dt>
          <dd>{{ client.running ? "Running" : "Stopped" }}</dd>
        </div>
        <div>
          <dt>TUN mode</dt>
          <dd>{{ client.tun ? client.tunState.device : "Off" }}</dd>
        </div>
        <div>
          <dt>System proxy</dt>
          <dd>{{ client.systemProxy ? "Backup available" : "Unmanaged" }}</dd>
        </div>
      </dl>
      <p v-if="client.recovery.reaped">Cleaned up {{ formatCount(client.recovery.reaped, "orphaned core process", "orphaned core processes") }} this session.</p>
      <FieldError v-if="client.recovery.pending">{{ client.recovery.warning || "Recovery is incomplete. Try again." }}</FieldError>
    </CardContent>
    <Separator />
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <Wrench />
        Repair network
      </CardTitle>
      <CardDescription>
        This turns off TUN, restores the previous system proxy settings and stops the Kashton core and any orphaned processes it owns. Active proxy connections will close. Subscriptions and preferences are preserved.
      </CardDescription>
    </CardHeader>
    <CardFooter class="flex flex-wrap gap-3">
      <Button type="button" :disabled="client.busy || repairing" @click="repair">
        {{ repairing ? "Repairing…" : "Repair network" }}
      </Button>
      <span role="status">
        {{ complete ? (client.desktop ? "Repair complete. The core is stopped." : "Demo repair complete. System network settings were unchanged.") : "" }}
      </span>
    </CardFooter>
  </Card>
</template>
