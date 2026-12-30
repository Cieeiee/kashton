<script setup lang="ts">
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { Separator } from "@/components/ui/separator";
import { SidebarInset, SidebarProvider, SidebarTrigger } from "@/components/ui/sidebar";
import { computed, onMounted } from "vue";
import { RouterView, useRoute } from "vue-router";
import { Power, Info } from "@lucide/vue";
import AppSidebar from "@/components/AppSidebar.vue";
import { useClientStore } from "@/stores/client";
import { useUpdatesStore } from "@/stores/updates";

const client = useClientStore();
const route = useRoute();
const powerLabel = () => (client.running ? "Stop" : "Start") + (client.desktop ? " core" : " demo");
const updates = useUpdatesStore();
const runtime = computed(() => !client.desktop ? "Preview" : updates.current ? "v" + updates.current : "Desktop");
onMounted(updates.start);
</script>

<template>
  <SidebarProvider>
    <AppSidebar :runtime="runtime" />
    <SidebarInset class="min-w-0">
      <header class="flex flex-wrap items-center gap-2 p-4">
        <SidebarTrigger aria-label="Toggle sidebar" />
        <h1 class="text-lg font-semibold">{{ route.meta.title }}</h1>
        <Dialog>
          <DialogTrigger as-child>
            <Button variant="ghost" size="sm">
              <span class="max-sm:sr-only">{{ client.desktop ? client.version || "Mihomo" : "Demo mode" }}</span>
              <Info />
            </Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{{ client.desktop ? "Mihomo core" : "Demo mode" }}</DialogTitle>
              <DialogDescription v-if="client.desktop">
                {{ client.running ? "HTTP / SOCKS5 proxy at 127.0.0.1:" + client.port + "." : "The core is stopped." }}
                <template v-if="client.running && client.settings.httpPort">
                  HTTP port {{ client.settings.httpPort }}.
                </template>
                <template v-if="client.running && client.settings.socksPort">
                  SOCKS5 port {{ client.settings.socksPort }}.
                </template>
                {{ client.systemProxy ? "System proxy is on." : "You can enable the system proxy in the sidebar." }}
                Stopping the core or quitting Kashton turns off TUN and attempts to restore your network settings.
                <template v-if="client.tun">
                  TUN adapter {{ client.tunState.device }}, outbound interface {{ client.tunState.outbound }}.
                </template>
              </DialogDescription>
              <DialogDescription v-else>
                This preview uses sample traffic, nodes and connections. Proxy switches only affect this session. Preferences are saved in your browser without changing your system network settings.
              </DialogDescription>
            </DialogHeader>
          </DialogContent>
        </Dialog>
        <Badge class="ml-auto" role="status" :variant="client.running ? 'secondary' : 'outline'">
          {{ client.authorizing ? "Awaiting approval" : client.busy ? "Working" : client.running ? "Running" : "Stopped" }}
        </Badge>
        <Button
          variant="outline"
          size="icon-sm"
          :disabled="client.busy"
          :title="powerLabel()"
          :aria-label="powerLabel()"
          @click="client.toggleRunning"
        >
          <Power />
        </Button>
      </header>
      <Separator />
      <div class="grid min-w-0 grid-cols-1 gap-4 p-4 lg:p-6">
        <Alert v-if="updates.available && route.query.tab !== 'updates'">
          <AlertDescription>
            Kashton v{{ updates.release?.version }} {{ updates.ready ? "is ready to install." : "is available." }}
            <Button as-child variant="link"><RouterLink to="/settings?tab=updates">View update</RouterLink></Button>
          </AlertDescription>
        </Alert>
        <Alert v-if="client.recovery.pending" variant="destructive">
          <AlertDescription>Network recovery is incomplete. Open Settings → Network repair to retry.</AlertDescription>
        </Alert>
        <Alert v-if="client.error || (client.desktop && client.proxyWarning)" variant="destructive">
          <AlertDescription>{{ client.error || (client.desktop && client.proxyWarning) }}</AlertDescription>
        </Alert>
        <RouterView />
      </div>
    </SidebarInset>
  </SidebarProvider>
</template>
