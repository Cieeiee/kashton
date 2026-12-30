import { invoke } from "@tauri-apps/api/core";
import { ref } from "vue";
import { useClientStore } from "@/stores/client";

export interface ProxyInfo {
  name: string;
  type: string;
  now?: string;
  all?: string[];
  fixed?: string;
  alive?: boolean;
  udp?: boolean;
  history?: { time: string; delay: number }[];
}
export interface Provider { proxies: ProxyInfo[]; vehicleType: string }
export interface RuleProvider { ruleCount: number; behavior: string; updatedAt?: string }
export type Maintenance = "upgradeUi" | "geoConfig" | "geoUpgrade" | "flushDns" | "flushFakeIp" | "gc";
type Request =
  | { kind: "groups" | "proxies" | "providers" | "ruleProviders" | Maintenance }
  | { kind: "group" | "proxy" | "groupDelay" | "proxyDelay" | "unfix" | "updateRules" | "reloadProvider" | "checkProvider"; name: string }
  | { kind: "pin"; name: string; node: string }
  | { kind: "providerNode"; provider: string; name: string }
  | { kind: "dns"; name: string; record: string }
  | { kind: "read" | "delete"; key: string }
  | { kind: "save"; key: string; data: string }
  | { kind: "export"; report: "heap" | "allocs" }
  | { kind: "profile"; report: "index" | "heap" | "allocs" };

const storage = new Map<string, string>();
const pins = new Map<string, string>();

// The browser preview never sends controller requests or downloads resources.
function preview(request: Request, client: ReturnType<typeof useClientStore>) {
  const nodes = client.nodes.map(n => ({ name: n.name, type: n.protocol, alive: true, udp: true,
    history: n.latency ? [{ delay: n.latency, time: new Date().toISOString() }] : [] }));
  const all = nodes.map(n => n.name);
  const fixed = pins.get("AUTO");
  const groups: ProxyInfo[] = client.groups.length
    ? client.groups.map(g => ({ name: g.name, type: "Selector", now: g.now ?? undefined, all: g.members }))
    : [{ name: "PROXY", type: "Selector", now: client.features.automatic ? "AUTO" : all[client.selected], all }];
  if (client.features.automatic) groups.push({ name: "AUTO", type: "URLTest", now: fixed || all[0], all, fixed });
  switch (request.kind) {
    case "groups": return { proxies: groups };
    case "proxies": return { proxies: Object.fromEntries([...groups, ...nodes].map(n => [n.name, n])) };
    case "group": case "proxy": case "providerNode": return [...groups, ...nodes].find(n => n.name === request.name);
    case "groupDelay": return Object.fromEntries(client.nodes.map(n => [n.name, n.latency || 0]));
    case "proxyDelay": return { delay: 38 };
    case "providers": return { providers: { demo: { vehicleType: "HTTP", proxies: nodes } } };
    case "ruleProviders": return { providers: {
      ...(client.features.directDomains && { "direct-domains": { ruleCount: 12, behavior: "Domain" } }),
      ...Object.fromEntries((client.activeProfile?.ruleProviderNames ?? []).map(name => [name, { ruleCount: 38, behavior: "Domain" }])),
    } };
    case "pin": pins.set(request.name, request.node); break;
    case "unfix": pins.delete(request.name); break;
    case "read": return storage.get(request.key) ?? "null";
    case "save": storage.set(request.key, request.data); break;
    case "delete": storage.delete(request.key); break;
    case "dns": return { Status: 0, Answer: [{ name: request.name, type: request.record, TTL: 60, data: request.record === "AAAA" ? "2001:db8::1" : "192.0.2.1" }] };
    case "profile": return "Core profiling reports are unavailable in demo mode.";
  }
  return null;
}

export function useController() {
  const client = useClientStore();
  const pending = ref(false);
  const feedback = ref("");
  const failed = ref(false);
  async function api<T>(request: Request): Promise<T> {
    if (!client.running) throw new Error("Start the core first");
    return client.desktop ? invoke<T>("controller", { api: request }) : preview(request, client) as T;
  }
  async function run(work: () => Promise<unknown>, message = "") {
    if (pending.value) return;
    pending.value = true;
    feedback.value = "";
    failed.value = false;
    try {
      if (await work() !== false && message) feedback.value = client.desktop ? message : "Demo · " + message;
    } catch (e) {
      failed.value = true;
      feedback.value = e instanceof Error ? e.message : String(e);
    } finally {
      pending.value = false;
    }
  }
  return { api, run, pending, feedback, failed };
}
