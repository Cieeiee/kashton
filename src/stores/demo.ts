import { initialGfwList, policyNames, type GfwSettings } from "@/lib/gfwlist";
import { previewTun, savePreviewTun, type TunSettings } from "@/lib/tun";
import { computed, onScopeDispose, ref, watch } from "vue";
import { defineStore } from "pinia";
import { loadDemoSettings, saveDemoSettings, type Settings } from "@/lib/settings";
import { useNodeHealth } from "./health";
import { createConnections, type LogEntry, type LogLevel } from "@/lib/activity";

const exampleNodes = [
  { name: "Tokyo, Japan 01", country: "jp", latency: 32, protocol: "Trojan" },
  { name: "Tokyo, Japan 02", country: "jp", latency: 46, protocol: "Shadowsocks" },
  { name: "Singapore 01", country: "sg", latency: 63, protocol: "Trojan" },
  { name: "Los Angeles, US 01", country: "us", latency: 158, protocol: "VMess" },
];

export interface PolicyGroup {
  name: string;
  type: string;
  members: string[];
  now: string | null;
}

export interface Profile {
  providerCount?: number;
  ruleProviderNames?: string[];
  subRules?: Record<string, string[]>;
  groupCount?: number;
  ruleCount?: number;
  id: number;
  name: string;
  url: string;
  nodes: { name: string; provider?: string; country: string; latency: number | null; protocol: string }[];
  selected: number;
  updatedAt: number;
  quota?: { used: number; total: number };
  expiresAt?: number;
  icon: "mountain" | "waves" | "wind" | "link";
}

function initialProfiles(): Profile[] {
  const now = Date.now();
  const day = 86_400_000;
  return [
    {
      id: 1, name: "Mountain Network", url: "https://mountain.example/sub", icon: "mountain",
      nodes: exampleNodes.map((n, i) => ({ ...n, provider: i < 2 ? "Japan" : "International" })),
      providerCount: 2, ruleProviderNames: ["Streaming sites"],
      subRules: { "Media routing": ["RULE-SET,Streaming sites,Video", "MATCH,Main"] },
      groupCount: 3, ruleCount: 3, selected: 0, updatedAt: now - 12 * 60_000,
      quota: { used: 86.4, total: 200 }, expiresAt: now + 26 * day,
    },
    {
      id: 2, name: "Tidal Network", url: "https://tide.example/sub", icon: "waves",
      nodes: [exampleNodes[2], exampleNodes[0], exampleNodes[3]], selected: 0,
      updatedAt: now - 2 * 3_600_000, quota: { used: 18.2, total: 100 }, expiresAt: now + 64 * day,
    },
    {
      id: 3, name: "Breeze Backup", url: "https://breeze.example/sub", icon: "wind",
      nodes: [exampleNodes[3], exampleNodes[1]], selected: 0, updatedAt: now - day,
      quota: { used: 42.6, total: 50 }, expiresAt: now + 4 * day,
    },
  ];
}

export const rules = [
  { type: "DOMAIN", match: "localhost", policy: "Direct" },
  { type: "IP-CIDR", match: "192.168.0.0/16", policy: "Direct" },
  { type: "MATCH", match: "All other traffic", policy: "Proxies" },
] as const;

export const modes = ["Rule", "Global", "Direct"] as const;
export type Mode = typeof modes[number];

const clock = new Intl.DateTimeFormat("en-US", { hourCycle: "h23", hour: "2-digit", minute: "2-digit", second: "2-digit" });
export const formatTime = (seconds: number) => clock.format(seconds * 1000);
export const nowSeconds = () => Math.floor(Date.now() / 1000);

// Deterministic synthetic samples keep the time windows in sync.
function sample(t: number) {
  const wave = (period: number) => Math.sin(t * 2 * Math.PI / period);
  const down = 16 + 6 * wave(23) + 4.4 * wave(10.6) + 2 * wave(4.4) + 1.8 * wave(7.9);
  const up = 4.2 + 1.6 * wave(16) + 0.9 * wave(7.2) + 0.6 * wave(3.8);
  return { down, up };
}

export const useDemoStore = defineStore("demo", () => {
  const running = ref(true);
  const ws = ref(false);
  const features = ref({ dns: false, automatic: false, directDomains: "" });
  const previewList = ref(initialGfwList());
  const settings = ref(loadDemoSettings());
  const systemProxy = ref(true);
  const tunState = ref(previewTun());
  const tun = computed(() => tunState.value.enabled);
  function setTun(enabled: boolean) {
    const state = tunState.value;
    state.enabled = enabled;
    state.device = enabled ? state.settings.device || "MihomoDesktop" : null;
    state.outbound = enabled ? state.settings.outbound || "Wi-Fi" : null;
  }
  const mode = ref<Mode>("Rule");
  const profiles = ref(initialProfiles());
  const activeId = ref<number | null>(profiles.value[0].id);
  let nextId = profiles.value.length + 1;
  const activeProfile = computed(() => profiles.value.find(item => item.id === activeId.value));
  const nodes = computed(() => activeProfile.value?.nodes ?? []);
  const health = useNodeHealth(activeProfile, running, ref(false), async (_, node) => {
    const base = node.latency ?? 40;
    await new Promise(resolve => window.setTimeout(resolve, 400 + base * 5));
    return base + 5 + Math.floor(Math.random() * 25);
  });
  const selected = computed(() => activeProfile.value?.selected ?? -1);
  const current = computed(() => nodes.value[selected.value]);
  const demoChoices = ref(["", "Main", "Main"]);
  const groups = computed<PolicyGroup[]>(() => {
    if (!running.value || !activeProfile.value?.groupCount) return [];
    return [
      { name: "Main", type: "select", members: nodes.value.map(n => n.name), now: features.value.automatic ? "AUTO" : current.value?.name },
      ...["Video", "Music"].map((name, i) => ({
        name, type: "select", members: ["Main", "DIRECT", ...nodes.value.map(n => n.name)], now: demoChoices.value[i + 1],
      })),
    ];
  });
  const gfwList = computed(() => {
    const { settings } = previewList.value;
    const names = policyNames(groups.value, features.value.automatic);
    const policy = names.includes(settings.group) ? settings.group : names[0];
    return { ...previewList.value, effectiveGroup: running.value && settings.enabled ? policy : "" };
  });
  const demoRules = ref<{ type: string; match: string; policy: string; hits: number; index: number; disabled: boolean }[]>([]);
  watch(() => gfwList.value.effectiveGroup, policy => {
    const rows: { type: string; match: string; policy: string; hits: number }[] =
      rules.map((rule, index) => ({ ...rule, hits: [5, 9, 240][index] }));
    if (policy) {
      rows.splice(-1, 0, { type: "RULE-SET", match: "gfwlist", policy, hits: 0 });
    }
    demoRules.value = rows.map((row, index) => ({ ...row, index, disabled: false }));
  }, { immediate: true });
  function selectGroup(group: string, member: string) {
    const i = groups.value.findIndex(g => g.name === group);
    if (i < 0 || !groups.value[i].members.includes(member)) return;
    if (i === 0) selectNode(nodes.value.findIndex(n => n.name === member));
    else demoChoices.value[i] = member;
    if (direct.value) mode.value = "Rule";
  }
  const direct = computed(() => mode.value === "Direct");
  const now = ref(nowSeconds());
  const timer = window.setInterval(() => { now.value = nowSeconds(); }, 1000);
  onScopeDispose(() => window.clearInterval(timer));

  const logs = ref<LogEntry[]>([]);
  let logId = 0;
  function log(message: string, source = "Client", level: LogLevel = "info", time = nowSeconds()) {
    logs.value.unshift({ id: ++logId, time: formatTime(time), level, source, message });
    if (logs.value.length > 500) logs.value.pop();
  }

  const sessions = ref(createConnections(now.value, true));
  const connections = computed(() => sessions.value.map(session => {
    const local = session.host === "localhost" ? "DOMAIN" : session.host.startsWith("192.168.0.") ? "IP-CIDR" : null;
    const match = demoRules.value.find(r => !r.disabled && (r.type === local || r.type === "MATCH"));
    const rule = mode.value === "Rule" ? match?.type ?? "—" : mode.value;
    const bypass = direct.value || (mode.value === "Rule" && match?.policy === "Direct");
    return { ...session, down: session.down * rates.value.down, up: session.up * rates.value.up, rule, outbound: bypass ? "Direct" : current.value?.name ?? "Direct" };
  }));

  const shares = computed(() => sessions.value.reduce((sum, session) => ({
    down: sum.down + session.down, up: sum.up + session.up,
  }), { down: 0, up: 0 }));

  function trafficAt(time: number) {
    const rate = sample(time);
    return { down: rate.down * shares.value.down, up: rate.up * shares.value.up };
  }
  const rates = computed(() => sample(now.value));

  function recordConnections(initial = false) {
    for (const item of connections.value) {
      log(item.host + ":" + item.port + " → " + item.outbound + " · " + item.rule,
        item.protocol, "info", initial ? item.startedAt : nowSeconds());
    }
  }

  log("Demo configuration loaded", "Core", "info", now.value - 430);
  log("Connection to backup.example.org timed out", "TCP", "error", now.value - 418);
  log("Backup unavailable. Switched to the main route.", "Proxies", "warn", now.value - 417);
  recordConnections(true);

  function disconnect(ids: string[]) {
    const targets = new Set(ids);
    const closed = sessions.value.filter(item => targets.has(item.id));
    sessions.value = sessions.value.filter(item => !targets.has(item.id));
    for (const item of closed) log("Disconnected " + item.host + ":" + item.port, item.protocol);
  }

  function reconnect() {
    if (!running.value || sessions.value.length) return;
    now.value = nowSeconds();
    sessions.value = createConnections(now.value);
    recordConnections();
  }

  function toggleRunning() {
    running.value = !running.value;
    if (!running.value) setTun(false);
    if (running.value) { reconnect(); demoRules.value.forEach(r => { r.disabled = false; }); }
    else sessions.value = [];
    log(running.value ? "Demo started" : "Demo stopped", "Core");
  }

  function selectNode(index: number) {
    if (!activeProfile.value || !nodes.value[index]) return;
    activeProfile.value.selected = index;
    if (direct.value) mode.value = "Rule";
    log("Selected " + current.value.name);
  }

  function activateProfile(profile: Profile) {
    activeId.value = profile.id;
    log("Switched subscription · " + profile.name);
  }

  function addProfile(name: string, url: string) {
    const profile: Profile = {
      id: nextId++, name, url, nodes: exampleNodes, selected: 0, icon: "link", updatedAt: Date.now(),
    };
    profiles.value.push(profile);
    if (activeId.value === null) activeId.value = profile.id;
    log("Subscription added · " + name);
  }

  function editProfile(profile: Profile, name: string, url: string) {
    if (profile.url !== url) {
      profile.updatedAt = Date.now();
      profile.nodes = exampleNodes;
      profile.selected = 0;
      profile.quota = undefined;
      profile.expiresAt = undefined;
    }
    profile.name = name;
    profile.url = url;
    log("Subscription edited · " + name);
  }

  function removeProfile(profile: Profile) {
    profiles.value = profiles.value.filter(item => item.id !== profile.id);
    if (activeId.value === profile.id) activeId.value = profiles.value[0]?.id ?? null;
    log("Subscription deleted · " + profile.name);
  }

  function refreshProfiles(profile?: Profile) {
    const now = Date.now();
    for (const item of profile ? [profile] : profiles.value) item.updatedAt = now;
    log(profile ? "Simulated update · " + profile.name : "Simulated update of all subscriptions");
  }

  function setMode(value: Mode) {
    mode.value = value;
    log("Proxy mode changed to " + value);
  }

  function toggleProxy(key: "systemProxy" | "tun") {
    if (key === "tun") setTun(!tun.value && running.value);
    else systemProxy.value = !systemProxy.value;
    const state = key === "systemProxy" ? systemProxy : tun;
    log((key === "systemProxy" ? "System proxy" : "TUN mode") + (state.value ? " enabled" : " disabled"));
  }

  return {
    desktop: false as const, busy: false, error: "", rules: demoRules, ws, features, custom: false,
    gfwList,
    updateGfwList(settings: GfwSettings, refresh = false) {
      const previous = previewList.value;
      const changed = previous.settings.url !== settings.url;
      const list = changed ? initialGfwList() : previous;
      previewList.value = settings.enabled && (refresh || !list.updatedAt)
        ? { ...list, settings, count: 4200, exceptions: 30, skipped: 20, updatedAt: nowSeconds() }
        : { ...list, settings };
      return true;
    },
    reload: () => true,
    transport: (value: boolean) => { ws.value = value; return true; },
    disableRule: (index: number, disabled: boolean) => { demoRules.value[index].disabled = disabled; },
    disconnectAll: () => disconnect(sessions.value.map(item => item.id)),
    configureFeatures(changes: Partial<typeof features.value>) {
      features.value = { ...features.value, ...changes };
      return true;
    },
    memory: computed(() => running.value ? "86.4" : "0"),
    tunState, authorizing: false,
    recovery: { pending: false, warning: null as string | null, reaped: 0 },
    repairNetwork() {
      health.cancel();
      if (running.value) toggleRunning();
      setTun(false);
      systemProxy.value = false;
      log("Simulated network repair");
      return true;
    },
    saveTun(settings: TunSettings) {
      if (tun.value || !savePreviewTun(settings)) return false;
      tunState.value.settings = { ...settings };
      return true;
    },
    running, systemProxy, tun, mode, current, selected, direct, logs, nodes, health, settings,
    saveSettings(value: Settings) {
      if (!saveDemoSettings(value)) return false;
      settings.value = { ...value };
      log("Demo preferences saved");
      return true;
    },
    now, connections, trafficAt, disconnect, reconnect, clearLogs: () => { logs.value = []; },
    profiles, activeProfile, activateProfile, addProfile, editProfile, removeProfile, refreshProfiles,
    toggleRunning, selectNode, setMode, toggleProxy, groups, selectGroup,
  };
});
