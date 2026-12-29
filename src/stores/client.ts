import { invoke, isTauri } from "@tauri-apps/api/core";
import { defineStore } from "pinia";
import { computed, onScopeDispose, ref, shallowRef } from "vue";
import { formatTime, nowSeconds, useDemoStore, type Mode, type Profile } from "./demo";
import type { LogEntry, LogLevel } from "@/lib/activity";

const modes = { 规则: "rule", 全局: "global", 直连: "direct" } as const;
type Source = Pick<Profile, "id" | "name" | "url">;
interface State {
  version: string;
  port: number;
  mode: string;
  active: number | null;
  selected: string;
  profiles: (Source & {
    updatedAt: string;
    nodes: { name: string; protocol: string; latency: number | null }[];
    usage?: { Upload: number; Download: number; Total: number; Expire: number };
  })[];
  rules: { type: string; payload: string; proxy: string }[];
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
  logs: string[];
  traffic: { downloadTotal: number; uploadTotal: number; memory: number; connections: Session[] | null };
}

function connection(item: Session, before: Counters | undefined, seconds: number) {
  const m = item.metadata;
  return {
    id: item.id, host: m.host || m.destinationIP || "—", port: Number(m.destinationPort),
    protocol: m.network.toUpperCase(), process: m.process || "未知进程",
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
  const busy = ref(false);
  const error = ref("");
  const version = ref("");
  const port = ref(0);
  const mode = ref<Mode>("规则");
  const profiles = shallowRef<Profile[]>([]);
  const active = ref<number | null>(null);
  const activeProfile = computed(() => profiles.value.find(p => p.id === active.value));
  const nodes = computed(() => running.value ? activeProfile.value?.nodes ?? [] : []);
  const selected = computed(() => activeProfile.value?.selected ?? -1);
  const direct = computed(() => mode.value === "直连");
  const rules = shallowRef<{ type: string; match: string; policy: string }[]>([]);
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

  function record(message: string, level: LogLevel = "info", source = "客户端", time = formatTime(nowSeconds())) {
    logs.value = [{ id: ++logId, message, level, time, source }, ...logs.value.slice(0, 499)];
  }

  function apply(state: State) {
    version.value = state.version;
    port.value = state.port;
    mode.value = (Object.keys(modes) as Mode[]).find(key => modes[key] === state.mode) ?? "规则";
    active.value = state.active;
    profiles.value = state.profiles.map(p => {
      const usage = p.usage;
      const gb = (value: number) => Math.round(value / 1e7) / 100;
      return {
        ...p, updatedAt: Date.parse(p.updatedAt), icon: "link",
        nodes: p.nodes.map(n => ({ ...n, latency: n.latency ?? 0, country: "" })),
        selected: p.nodes.findIndex(node => node.name === state.selected),
        quota: usage?.Total ? { used: gb(usage.Download + usage.Upload), total: gb(usage.Total) } : undefined,
        expiresAt: usage?.Expire ? usage.Expire * 1000 : undefined,
      };
    });
    rules.value = state.rules.map(r => ({ type: r.type, match: r.payload || "其余流量", policy: r.proxy }));
    running.value = true;
  }

  function reset() {
    running.value = false;
    rules.value = [];
    connections.value = [];
    totals = undefined;
    missedSamples = 0;
    previous.clear();
    history.clear();
    memory.value = "—";
    now.value = nowSeconds();
  }

  async function poll() {
    try {
      const { traffic, logs: lines } = await invoke<Sample>("mihomo", { action: { kind: "poll" } });
      if (missedSamples) error.value = "";
      missedSamples = 0;
      const stamp = performance.now();
      const elapsed = Math.max(0.001, (stamp - last) / 1000);
      last = stamp;
      const tick = nowSeconds();
      const current = { download: traffic.downloadTotal, upload: traffic.uploadTotal };
      history.set(tick, rates(current, totals, elapsed));
      for (const time of history.keys()) if (time < tick - 900) history.delete(time);
      totals = current;
      const sessions = traffic.connections ?? [];
      connections.value = sessions.map(s => connection(s, previous.get(s.id), elapsed));
      previous = new Map(sessions.map(s => [s.id, s]));
      now.value = tick;
      memory.value = traffic.memory ? (traffic.memory / 1e6).toFixed(1) : "—";
      for (const line of lines) {
        const match = line.match(/time="[^T]+T(\d\d:\d\d:\d\d).*?" level=(\w+) msg="(.*)"$/);
        const level = match?.[2] ?? "info";
        record(match?.[3] ?? line, level === "warning" ? "warn" : level === "info" || level === "debug" ? "info" : "error", "Mihomo", match?.[1]);
      }
    } catch (reason) {
      error.value = String(reason);
      record(error.value, "error");
      if (++missedSamples < 3) return;
      await invoke("mihomo", { action: { kind: "stop" } }).catch(() => {});
      reset();
    }
  }

  async function command(kind: string, args: Record<string, unknown> = {}) {
    if (busy.value) return false;
    busy.value = true;
    error.value = "";
    try {
      await polling;
      const state = await invoke<State | null>("mihomo", { action: { kind, ...args } });
      if (kind === "stop") {
        reset();
        record("已停止 Mihomo");
      } else if (state) {
        apply(state);
        if (kind === "start") record("已启动 Mihomo " + state.version);
      }
      return true;
    } catch (reason) {
      error.value = String(reason);
      record(error.value, "error");
      return false;
    } finally {
      busy.value = false;
    }
  }

  const timer = window.setInterval(() => {
    if (running.value && !busy.value && !polling) polling = poll().finally(() => { polling = undefined; });
  }, 1000);
  onScopeDispose(() => window.clearInterval(timer));
  void command("start");

  function configure(list: Source[], id: number | null) {
    return command("configure", { profiles: list.map(({ id, name, url }) => ({ id, name, url })), active: id });
  }

  return {
    desktop: true as const, running, busy, error, version, port, mode, direct, nodes, selected, profiles, activeProfile,
    rules, now, memory, connections, logs, clearLogs: () => { logs.value = []; },
    trafficAt: (time: number) => running.value && history.get(time) || { down: 0, up: 0 },
    toggleRunning: () => command(running.value ? "stop" : "start"),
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

