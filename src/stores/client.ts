import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { defineStore } from "pinia";
import { computed, onScopeDispose, ref, shallowRef } from "vue";
import { tunDefaults, type TunSettings, type TunStatus } from "@/lib/tun";
import { initialGfwList, type GfwSettings, type GfwStatus } from "@/lib/gfwlist";
import { useNodeHealth } from "./health";
import { formatTime, nowSeconds, useDemoStore, type Mode, type Profile, type PolicyGroup } from "./demo";
import { defaults, sameSettings, type Settings } from "@/lib/settings";
import type { LogEntry, LogLevel } from "@/lib/activity";

const modes = { Rule: "rule", Global: "global", Direct: "direct" } as const;
type Source = Pick<Profile, "id" | "name" | "url">;
export interface Features { dns: boolean; automatic: boolean; directDomains: string }
interface Status {
  recovery: { pending: boolean; warning: string | null; reaped: number };
  tun: TunStatus;
  features: Features;
  gfwList: GfwStatus;
  ws: boolean;
  custom: boolean;
  settings: Settings;
  running: boolean;
  systemProxy: boolean;
  proxySupported: boolean;
  active?: number | null;
  profiles?: Source[];
}
interface State {
  status?: Status;
  version: string;
  mode: string;
  active: number | null;
  selected: string;
  groups: PolicyGroup[];
  profiles: (Source & {
    providerCount: number;
    ruleProviderNames: string[];
    subRules: Record<string, string[]>;
    groupCount: number;
    ruleCount: number;
    updatedAt: string;
    nodes: { name: string; provider: string; protocol: string; latency: number | null }[];
    usage?: { Upload: number; Download: number; Total: number; Expire: number };
  })[];
  rules: { index: number; type: string; payload: string; proxy: string; extra?: { disabled: boolean; hitCount: number } }[];
}
interface Counters { download: number; upload: number }
interface Session extends Counters {
  id: string;
  start: string;
  rule: string;
  chains: string[];
  metadata: {
    network: string; process: string; host: string; destinationIP: string; destinationPort: string;
    sourceIP: string; sourcePort: string;
  };
}
interface Sample {
  proxyWarning: string | null;
  logs: { message: string; level: LogLevel; time: string }[];
  rates?: { down: number; up: number } | null;
  memory?: { inuse: number } | null;
  traffic: { downloadTotal: number; uploadTotal: number; memory: number; connections: Session[] | null };
}

function connection(item: Session, before: Counters | undefined, seconds: number) {
  const m = item.metadata;
  return {
    id: item.id, host: m.host || m.destinationIP || "—", port: Number(m.destinationPort),
    protocol: m.network.toUpperCase(), process: m.process || "Unknown process",
    source: m.sourceIP + ":" + m.sourcePort, rule: item.rule || "—",
    outbound: item.chains?.[0] || "—", startedAt: Math.floor(Date.parse(item.start) / 1000),
    ...rates(item, before, seconds),
  };
}

function rates(current: Counters, before: Counters | undefined, seconds: number) {
  const delta = (n: number) => Math.max(0, n) / 1_000_000 / seconds;
  return {
    down: before ? delta(current.download - before.download) : 0,
    up: before ? delta(current.upload - before.upload) : 0,
  };
}

const useKernelStore = defineStore("mihomo", () => {
  const running = ref(false);
  const ws = ref(false);
  const custom = ref(false);
  const gfwList = shallowRef(initialGfwList());
  const features = shallowRef<Features>({ dns: false, automatic: false, directDomains: "" });
  const busy = ref(false);
  const recovery = shallowRef<Status["recovery"]>({ pending: false, warning: null, reaped: 0 });
  const tunState = shallowRef<TunStatus>({
    platform: "", supported: false, enabled: false, elevated: false, device: null, outbound: null, settings: { ...tunDefaults },
  });
  const tun = computed(() => tunState.value.enabled);
  const authorizing = ref(false);
  const systemProxy = ref(false);
  const proxyWarning = ref("");
  const proxySupported = ref(false);
  const error = ref("");
  const version = ref("");
  const settings = shallowRef<Settings>({ ...defaults });
  const port = computed(() => settings.value.mixedPort);
  const mode = ref<Mode>("Rule");
  const groups = shallowRef<PolicyGroup[]>([]);
  const profiles = shallowRef<Profile[]>([]);
  const active = ref<number | null>(null);
  const activeProfile = computed(() => profiles.value.find(p => p.id === active.value));
  const nodes = computed(() => running.value ? activeProfile.value?.nodes ?? [] : []);
  const health = useNodeHealth(activeProfile, running, busy, (id, node) =>
    invoke("test_node", { id, name: node.name }));
  const selected = computed(() => activeProfile.value?.selected ?? -1);
  const direct = computed(() => mode.value === "Direct");
  const rules = shallowRef<{ index: number; type: string; match: string; policy: string; disabled: boolean; hits: number }[]>([]);
  const now = ref(nowSeconds());
  const memory = ref("—");
  const connections = shallowRef<ReturnType<typeof connection>[]>([]);
  const logs = shallowRef<LogEntry[]>([]);
  const history = new Map<number, ReturnType<typeof rates>>();
  let previous = new Map<string, Session>();
  let totals: Counters | undefined;
  let last = 0;
  let logId = 0;
  let polling: Promise<void> | undefined;
  let missedSamples = 0;

  function record(message: string, level: LogLevel = "info", source = "Client", time = formatTime(nowSeconds())) {
    logs.value = [{ id: ++logId, message, level, time, source }, ...logs.value.slice(0, 499)];
  }

  function apply(state: State) {
    version.value = state.version;
    groups.value = state.groups;
    mode.value = (Object.keys(modes) as Mode[]).find(key => modes[key] === state.mode) ?? "Rule";
    active.value = state.active;
    profiles.value = state.profiles.map(p => {
      const usage = p.usage;
      const gb = (value: number) => Math.round(value / 1e7) / 100;
      return {
        ...p, updatedAt: Date.parse(p.updatedAt), icon: "link",
        nodes: p.nodes.map(n => ({ ...n, country: "" })),
        selected: p.nodes.findIndex(node => node.name === state.selected),
        quota: usage?.Total ? { used: gb(usage.Download + usage.Upload), total: gb(usage.Total) } : undefined,
        expiresAt: usage?.Expire ? usage.Expire * 1000 : undefined,
      };
    });
    rules.value = state.rules.map((r, index) => ({ index: r.index ?? index, disabled: !!r.extra?.disabled, hits: r.extra?.hitCount ?? 0, type: r.type, match: r.payload || "All other traffic", policy: r.proxy }));
    running.value = true;
  }

  function reset() {
    running.value = false;
    rules.value = [];
    groups.value = [];
    connections.value = [];
    totals = undefined;
    missedSamples = 0;
    previous.clear();
    history.clear();
    memory.value = "—";
    now.value = nowSeconds();
  }

  function applyStatus(status: Status) {
    if (!sameSettings(status.settings, settings.value)) settings.value = status.settings;
    recovery.value = status.recovery;
    tunState.value = status.tun;
    ws.value = status.ws;
    custom.value = status.custom;
    features.value = status.features;
    gfwList.value = status.gfwList;
    systemProxy.value = status.systemProxy;
    if (!status.systemProxy) proxyWarning.value = "";
    proxySupported.value = status.proxySupported;
    if (!status.running) {
      reset();
      active.value = status.active ?? null;
      profiles.value = (status.profiles ?? []).map(p => ({
        ...p, icon: "link", nodes: [], updatedAt: 0, selected: -1,
      }));
    }
  }

  async function syncStatus() {
    const status = await invoke<Status>("mihomo", { action: { kind: "status" } });
    applyStatus(status);
  }

  async function poll() {
    try {
      const { traffic, rates: speed, memory: usage, logs: lines, proxyWarning: warning } = await invoke<Sample>("mihomo", { action: { kind: "poll" } });
      proxyWarning.value = warning ?? "";
      if (missedSamples) error.value = "";
      missedSamples = 0;
      const stamp = performance.now();
      const elapsed = Math.max(0.001, (stamp - last) / 1000);
      last = stamp;
      const tick = nowSeconds();
      const current = { download: traffic.downloadTotal, upload: traffic.uploadTotal };
      history.set(tick, speed ? { down: speed.down / 1e6, up: speed.up / 1e6 } : rates(current, totals, elapsed));
      for (const time of history.keys()) if (time < tick - 900) history.delete(time);
      totals = current;
      const sessions = traffic.connections ?? [];
      connections.value = sessions.map(s => connection(s, previous.get(s.id), elapsed));
      previous = new Map(sessions.map(s => [s.id, s]));
      now.value = tick;
      const bytes = usage?.inuse || traffic.memory;
      memory.value = bytes ? (bytes / 1e6).toFixed(1) : "—";
      for (const line of lines) record(line.message, line.level, "Mihomo", line.time);
    } catch (reason) {
      error.value = String(reason);
      record(error.value, "error");
      await syncStatus().catch(() => {});
      if (!running.value || ++missedSamples < 3) return;
      try {
        const result = await invoke<{ status: Status }>("mihomo", { action: { kind: "stop" } });
        applyStatus(result.status);
      } catch (reason) {
        error.value = String(reason);
        await syncStatus().catch(() => {});
      }
    }
  }

  // Native actions may finish while a command is in flight. Coalesce events
  // and fetch the committed snapshot without accidentally starting a stopped core.
  let trayUpdate: string | null | undefined;
  let gfwUpdate = false;
  async function refreshFromNative() {
    if (busy.value || (trayUpdate === undefined && !gfwUpdate)) return;
    gfwUpdate = false;
    const failure = trayUpdate;
    trayUpdate = undefined;
    await command("snapshot");
    if (failure) {
      error.value = failure;
      record(failure, "error");
    } else if (failure !== undefined) {
      record("Tray action synced");
    }
  }

  async function command(kind: string, args: Record<string, unknown> = {}) {
    if (busy.value) return false;
    if (["stop", "repairNetwork", "configure", "refresh", "restart", "restoreBundled", "upgrade", "features", "updateGfwList"].includes(kind)) health.cancel();
    busy.value = true;
    authorizing.value = kind === "tun" && !!args.enabled;
    error.value = "";
    try {
      await polling;
      const state = kind === "initialize"
        ? await invoke<State | { status: Status }>("initialize")
        : kind === "updateGfwList"
          ? await invoke<State | { status: Status }>("update_gfw_list", args)
          : await invoke<State | { status: Status } | null>("mihomo", { action: { kind, ...args } });
      if (kind === "refresh" && (args.id === null || args.id === active.value)) health.reset();
      if (["restart", "restoreBundled", "upgrade"].includes(kind)) { reset(); health.reset(); }
      if (state?.status) applyStatus(state.status);
      if (state && "version" in state) apply(state);
      if (kind === "settings") record("Core settings saved");
      if (kind === "repairNetwork") record("Network repaired. Core stopped.");
      if (kind === "stop") record("Mihomo stopped");
      if ((kind === "start" || kind === "initialize") && running.value) record("Started Mihomo " + version.value);
      if (kind === "tun") record(tun.value ? "TUN enabled · " + tunState.value.device : "TUN disabled");
      if (kind === "tunSettings") record("Virtual adapter settings saved");
      if (kind === "systemProxy") record(systemProxy.value ? "System proxy enabled" : "System proxy disabled");
      return true;
    } catch (reason) {
      error.value = String(reason);
      record(error.value, "error");
      await syncStatus().catch(() => {});
      return false;
    } finally {
      authorizing.value = false;
      busy.value = false;
      void refreshFromNative();
    }
  }

  const timer = window.setInterval(() => {
    if (running.value && !busy.value && !polling) polling = poll().finally(() => { polling = undefined; });
  }, 1000);
  onScopeDispose(() => window.clearInterval(timer));
  const trayListener = listen<string | null>("tray-update", event => {
    trayUpdate = event.payload;
    void refreshFromNative();
  }).catch(() => {
    record("Unable to monitor the tray. Reopen Kashton.", "warn");
  });
  const gfwListener = listen<boolean>("gfw-list-updating", event => {
    if (event.payload) {
      gfwList.value = { ...gfwList.value, updating: true };
      return;
    }
    gfwUpdate = true;
    void refreshFromNative();
  }).catch(() => record("Unable to monitor GFWList updates.", "warn"));
  onScopeDispose(() => {
    void trayListener.then(unlisten => unlisten?.());
    void gfwListener.then(unlisten => unlisten?.());
  });
  void command("initialize");

  function configure(list: Source[], id: number | null) {
    return command("configure", { profiles: list.map(({ id, name, url }) => ({ id, name, url })), active: id });
  }

  return {
    desktop: true as const, running, busy, error, version, port, mode, direct, nodes, selected, profiles, activeProfile,
    ws, custom, features, gfwList,
    updateGfwList: (settings: GfwSettings, refresh = false) => command("updateGfwList", { settings, refresh }),
    transport: (ws: boolean) => command("transport", { ws }),
    maintenance: (kind: "restart" | "restoreBundled" | "upgrade", alpha: boolean, force: boolean) => command(kind, { alpha, force }),
    configureFeatures: (changes: Partial<Features>) => command("features", { features: { ...features.value, ...changes } }),
    disableRule: (index: number, disabled: boolean) => command("disableRule", { index, disabled }),
    reload: () => command("start"),
    disconnectAll: () => command("disconnectAll"),
    rules, now, memory, connections, logs, clearLogs: () => { logs.value = []; },
    trafficAt: (time: number) => running.value && history.get(time) || { down: 0, up: 0 },
    systemProxy, proxySupported, proxyWarning, health, settings, tunState, tun, authorizing, recovery,
    repairNetwork: () => command("repairNetwork"),
    saveTun: (settings: TunSettings) => command("tunSettings", { settings }),
    saveSettings: (value: Settings) => command("settings", { settings: value }),
    toggleProxy: (key: "systemProxy" | "tun") =>
      command(key, { enabled: key === "tun" ? !tun.value : !systemProxy.value }),
    toggleRunning: () => command(running.value ? "stop" : "start"),
    groups,
    selectGroup: (group: string, member: string) => command("selectGroup", { id: active.value, group, member }),
    selectNode: (index: number) => command("select", { name: nodes.value[index].name }),
    setMode: (value: Mode) => command("mode", { mode: modes[value] }),
    disconnect: (ids: string[]) => command("disconnect", { ids }),
    activateProfile: (p: Profile) => configure(profiles.value, p.id),
    addProfile(name: string, url: string) {
      const id = 1 + Math.max(0, ...profiles.value.map(p => p.id));
      return configure([...profiles.value, { id, name, url }], active.value ?? id);
    },
    editProfile: (p: Profile, name: string, url: string) =>
      configure(profiles.value.map(item => item.id === p.id ? { id: p.id, name, url } : item), active.value),
    removeProfile(p: Profile) {
      const remaining = profiles.value.filter(item => item.id !== p.id);
      return configure(remaining, p.id === active.value ? remaining[0]?.id ?? null : active.value);
    },
    refreshProfiles: (p?: Profile) => command("refresh", { id: p?.id ?? null }),
  };
});

export function useClientStore() {
  return isTauri() ? useKernelStore() : useDemoStore();
}

