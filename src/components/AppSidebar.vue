<script setup lang="ts">
import { Field, FieldLabel } from "@/components/ui/field";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarSeparator,
  useSidebar,
} from "@/components/ui/sidebar";
import { Switch } from "@/components/ui/switch";
import { watch } from "vue";
import { RouterLink, useRoute } from "vue-router";
import { Globe2, ShieldCheck } from "@lucide/vue";
import SidebarTraffic from "@/components/SidebarTraffic.vue";
import { navigation } from "@/router";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const route = useRoute();
defineProps<{ runtime: string }>();
const { setOpenMobile } = useSidebar();
watch(
  () => route.path,
  () => setOpenMobile(false),
);
const switches = [
  { key: "systemProxy", name: "System proxy", icon: Globe2 },
  { key: "tun", name: "TUN mode", icon: ShieldCheck },
] as const;
function switchHint(item: (typeof switches)[number]) {
  if (!client.desktop) return item.name;
  if (item.key === "tun") {
    if (!client.tunState.supported) return "TUN is unavailable on this platform";
    if (client.recovery.pending) return "Repair the network in Settings first";
    if (client.tun) return "Disable TUN · " + client.tunState.device;
    if (!client.running) return "Start the core first";
    return client.tunState.settings.autoRoute ? "Request administrator access and route traffic through TUN" : "Request administrator access and create a virtual adapter";
  }
  if (client.systemProxy) return "Disable the system proxy and restore previous settings";
  if (!client.running) return "Start the core first";
  if (!client.proxySupported) return "System proxy control is unavailable on this platform";
  return "Set the system proxy to 127.0.0.1:" + client.port;
}
</script>

<template>
  <Sidebar>
    <SidebarHeader>
      <SidebarMenu>
        <SidebarMenuItem>
          <SidebarMenuButton size="lg" as-child>
            <RouterLink to="/proxies">
              <img src="/mark.svg" width="24" height="24" alt="" />
              Kashton
              <SidebarMenuBadge>{{ runtime }}</SidebarMenuBadge>
            </RouterLink>
          </SidebarMenuButton>
        </SidebarMenuItem>
      </SidebarMenu>
    </SidebarHeader>
    <SidebarContent>
      <SidebarGroup>
        <nav aria-label="Main navigation">
          <SidebarMenu>
            <SidebarMenuItem v-for="item in navigation" :key="item.path">
              <SidebarMenuButton as-child :is-active="route.path === item.path">
                <RouterLink :to="item.path" @click="setOpenMobile(false)">
                  <component :is="item.icon" />
                  <span>{{ item.title }}</span>
                </RouterLink>
              </SidebarMenuButton>
            </SidebarMenuItem>
          </SidebarMenu>
        </nav>
      </SidebarGroup>
      <SidebarGroup class="mt-auto" aria-label="Network controls">
        <SidebarTraffic />
      </SidebarGroup>
    </SidebarContent>
    <SidebarSeparator />
    <SidebarFooter>
      <Field v-for="item in switches" :key="item.key" orientation="horizontal" :title="switchHint(item)">
        <FieldLabel :for="item.key">
          <component :is="item.icon" :size="16" />
          {{ item.key === "tun" && client.authorizing ? "Authorizing…" : item.name }}
        </FieldLabel>
        <Switch
          :id="item.key"
          :aria-label="item.name"
          :disabled="
            client.busy ||
            (item.key === 'tun'
              ? !client.tunState.supported || !client.running || client.recovery.pending
              : client.desktop && (!client.proxySupported || (!client.running && !client.systemProxy)))
          "
          :model-value="item.key === 'systemProxy' ? client.systemProxy : client.tun"
          @update:model-value="client.toggleProxy(item.key)"
        />
      </Field>
    </SidebarFooter>
  </Sidebar>
</template>
