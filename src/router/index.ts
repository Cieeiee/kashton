import { createRouter, createWebHashHistory } from "vue-router";
import { Network, Layers3, ListFilter, Cable, ScrollText, Settings, Wrench } from "@lucide/vue";
import ProxiesView from "@/views/ProxiesView.vue";

export const navigation = [
  { path: "/proxies", name: "proxies", title: "Proxies", icon: Network, component: ProxiesView },
  { path: "/profiles", name: "profiles", title: "Subscriptions", icon: Layers3, component: () => import("@/views/ProfilesView.vue") },
  { path: "/rules", name: "rules", title: "Rules", icon: ListFilter, component: () => import("@/views/RulesView.vue") },
  { path: "/connections", name: "connections", title: "Connections", icon: Cable, component: () => import("@/views/ConnectionsView.vue") },
  { path: "/logs", name: "logs", title: "Logs", icon: ScrollText, component: () => import("@/views/LogsView.vue") },
  { path: "/tools", name: "tools", title: "Tools", icon: Wrench, component: () => import("@/views/ToolsView.vue") },
  { path: "/settings", name: "settings", title: "Settings", icon: Settings, component: () => import("@/views/SettingsView.vue") },
];

export const router = createRouter({
  history: createWebHashHistory(),
  scrollBehavior: () => ({ top: 0 }),
  routes: [
    ...navigation.map(({ path, name, title, component }) => ({ path, name, component, meta: { title } })),
    {
      path: "/",
      redirect: to => {
        if (to.hash === "#rules" || to.hash === "#proxies") return { path: "/" + to.hash.slice(1), hash: "" };
        return "/proxies";
      },
    },
    { path: "/:pathMatch(.*)*", redirect: "/proxies" },
  ],
});
