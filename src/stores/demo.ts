import { computed, onScopeDispose, ref } from "vue";
import { defineStore } from "pinia";
import { createConnections, type LogEntry, type LogLevel } from "@/lib/activity";

const exampleNodes = [
  { name: "日本 · 东京 01", country: "jp", latency: 32, protocol: "Trojan" },
  { name: "日本 · 东京 02", country: "jp", latency: 46, protocol: "Shadowsocks" },
  { name: "新加坡 01", country: "sg", latency: 63, protocol: "Trojan" },
  { name: "美国 · 洛杉矶 01", country: "us", latency: 158, protocol: "VMess" },
];

export interface Profile {
  id: number;
  name: string;
  url: string;
  nodes: typeof exampleNodes;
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
      id: 1, name: "山岚网络", url: "https://mountain.example/sub", icon: "mountain",
      nodes: exampleNodes, selected: 0, updatedAt: now - 12 * 60_000,
      quota: { used: 86.4, total: 200 }, expiresAt: now + 26 * day,
    },
    {
      id: 2, name: "潮汐专线", url: "https://tide.example/sub", icon: "waves",
      nodes: [exampleNodes[2], exampleNodes[0], exampleNodes[3]], selected: 0,
      updatedAt: now - 2 * 3_600_000, quota: { used: 18.2, total: 100 }, expiresAt: now + 64 * day,
    },
    {
      id: 3, name: "南风备用", url: "https://breeze.example/sub", icon: "wind",
      nodes: [exampleNodes[3], exampleNodes[1]], selected: 0, updatedAt: now - day,
      quota: { used: 42.6, total: 50 }, expiresAt: now + 4 * day,
    },
  ];
}

export const rules = [
  { type: "DOMAIN", match: "localhost", policy: "直连" },
  { type: "IP-CIDR", match: "192.168.0.0/16", policy: "直连" },
  { type: "MATCH", match: "其余流量", policy: "代理" },
] as const;

export const modes = ["规则", "全局", "直连"] as const;
export type Mode = typeof modes[number];

const clock = new Intl.DateTimeFormat("zh-CN", { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" });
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
  const systemProxy = ref(true);
  const tun = ref(false);
  const mode = ref<Mode>("规则");
  const profiles = ref(initialProfiles());
  const activeId = ref<number | null>(profiles.value[0].id);
  let nextId = profiles.value.length + 1;
  const activeProfile = computed(() => profiles.value.find(item => item.id === activeId.value));
  const nodes = computed(() => activeProfile.value?.nodes ?? []);
  const selected = computed(() => activeProfile.value?.selected ?? -1);
  const current = computed(() => nodes.value[selected.value]);
  const direct = computed(() => mode.value === "直连");
  const now = ref(nowSeconds());
  const timer = window.setInterval(() => { now.value = nowSeconds(); }, 1000);
  onScopeDispose(() => window.clearInterval(timer));

  const logs = ref<LogEntry[]>([]);
  let logId = 0;
  function log(message: string, source = "客户端", level: LogLevel = "info", time = nowSeconds()) {
    logs.value.unshift({ id: ++logId, time: formatTime(time), level, source, message });
    if (logs.value.length > 500) logs.value.pop();
  }

  const sessions = ref(createConnections(now.value, true));
  const connections = computed(() => sessions.value.map(session => {
    const local = session.host === "localhost" ? "DOMAIN" : session.host.startsWith("192.168.0.") ? "IP-CIDR" : null;
    const rule = mode.value === "规则" ? local ?? "MATCH" : mode.value;
    const bypass = direct.value || (mode.value === "规则" && local);
    return { ...session, down: session.down * rates.value.down, up: session.up * rates.value.up, rule, outbound: bypass ? "直连" : current.value?.name ?? "直连" };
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

  log("已加载演示配置", "内核", "info", now.value - 430);
  log("backup.example.org 连接超时", "TCP", "error", now.value - 418);
  log("备用线路不可用，已切换至主线路", "代理", "warn", now.value - 417);
  recordConnections(true);

  function disconnect(ids: string[]) {
    const targets = new Set(ids);
    const closed = sessions.value.filter(item => targets.has(item.id));
    sessions.value = sessions.value.filter(item => !targets.has(item.id));
    for (const item of closed) log("已断开 " + item.host + ":" + item.port, item.protocol);
  }

  function reconnect() {
    if (!running.value || sessions.value.length) return;
    now.value = nowSeconds();
    sessions.value = createConnections(now.value);
    recordConnections();
  }

  function toggleRunning() {
    running.value = !running.value;
    if (running.value) reconnect();
    else sessions.value = [];
    log(running.value ? "已启动演示" : "已停止演示", "内核");
  }

  function selectNode(index: number) {
    if (!activeProfile.value || !nodes.value[index]) return;
    activeProfile.value.selected = index;
    if (direct.value) mode.value = "规则";
    log("已选择 " + current.value.name);
  }

  function activateProfile(profile: Profile) {
    activeId.value = profile.id;
    log("已切换订阅 · " + profile.name);
  }

  function addProfile(name: string, url: string) {
    const profile: Profile = {
      id: nextId++, name, url, nodes: exampleNodes, selected: 0, icon: "link", updatedAt: Date.now(),
    };
    profiles.value.push(profile);
    if (activeId.value === null) activeId.value = profile.id;
    log("已添加订阅 · " + name);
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
    log("已编辑订阅 · " + name);
  }

  function removeProfile(profile: Profile) {
    profiles.value = profiles.value.filter(item => item.id !== profile.id);
    if (activeId.value === profile.id) activeId.value = profiles.value[0]?.id ?? null;
    log("已删除订阅 · " + profile.name);
  }

  function refreshProfiles(profile?: Profile) {
    const now = Date.now();
    for (const item of profile ? [profile] : profiles.value) item.updatedAt = now;
    log(profile ? "已模拟更新订阅 · " + profile.name : "已模拟更新全部订阅");
  }

  function setMode(value: Mode) {
    mode.value = value;
    log("代理模式已切换为" + value);
  }

  function toggleProxy(key: "systemProxy" | "tun") {
    const state = key === "systemProxy" ? systemProxy : tun;
    state.value = !state.value;
    log((key === "systemProxy" ? "系统代理" : "TUN 模式") + (state.value ? "已开启" : "已关闭"));
  }

  return {
    desktop: false as const, busy: false, error: "", rules, memory: computed(() => running.value ? "86.4" : "0"),
    running, systemProxy, tun, mode, current, selected, direct, logs, nodes,
    now, connections, trafficAt, disconnect, reconnect, clearLogs: () => { logs.value = []; },
    profiles, activeProfile, activateProfile, addProfile, editProfile, removeProfile, refreshProfiles,
    toggleRunning, selectNode, setMode, toggleProxy,
  };
});
