export const stacks = { mixed: "Mixed", system: "System", gvisor: "gVisor" } as const;

export interface TunSettings {
  device: string;
  outbound: string;
  stack: keyof typeof stacks;
  mtu: number;
  autoRoute: boolean;
  strictRoute: boolean;
  bypassLan: boolean;
  dnsHijack: boolean;
  dnsServer: string;
}

export interface TunStatus {
  platform: string;
  supported: boolean;
  elevated: boolean;
  enabled: boolean;
  device: string | null;
  outbound: string | null;
  settings: TunSettings;
}

export const tunDefaults: Readonly<TunSettings> = {
  device: "", outbound: "", stack: "mixed", mtu: 1500, autoRoute: true, strictRoute: false,
  bypassLan: true, dnsHijack: false, dnsServer: "1.1.1.1",
};

export function sameTun(a: TunSettings, b: TunSettings) {
  return (Object.keys(tunDefaults) as (keyof TunSettings)[]).every(key => a[key] === b[key]);
}

export function validateTun(value: TunSettings, platform: string) {
  if (!value || typeof value.device !== "string" || typeof value.outbound !== "string" ||
      typeof value.dnsServer !== "string" || !Object.prototype.hasOwnProperty.call(stacks, value.stack) ||
      [value.autoRoute, value.strictRoute, value.bypassLan, value.dnsHijack].some(v => typeof v !== "boolean")) {
    return "Invalid virtual adapter settings";
  }
  if (!Number.isInteger(value.mtu) || value.mtu < 1280 || value.mtu > 9000) return "MTU must be an integer between 1280 and 9000";
  if (!/^[a-zA-Z0-9_-]{0,32}$/.test(value.device)) return "Use up to 32 letters, numbers, hyphens or underscores for the device name";
  if (value.device && platform === "macos" && (!/^utun(0|[1-9]\d*)$/.test(value.device) || Number(value.device.slice(4)) > 32767)) {
    return "On macOS, use utun followed by a number, such as utun9";
  }
  if (value.outbound !== value.outbound.trim() || /\p{Cc}/u.test(value.outbound) || new TextEncoder().encode(value.outbound).length > 256) return "Invalid outbound interface name";
  if (value.device && value.device === value.outbound) return "The outbound interface and virtual adapter must have different names";
  if (!value.autoRoute && value.strictRoute) return "Strict routing requires auto route";
  if (value.dnsHijack) {
    const parts = value.dnsServer.split(".");
    if (parts.length !== 4 || parts.some(p => !/^(0|[1-9]\d{0,2})$/.test(p) || Number(p) > 255) ||
        parts[0] === "127" || (Number(parts[0]) >= 224 && Number(parts[0]) <= 239) ||
        ["0.0.0.0", "255.255.255.255"].includes(value.dnsServer)) return "Enter a valid non-loopback IPv4 DNS server address";
  }
}

const demoKey = "mihomo.preview.tun";
export function previewTun(): TunStatus {
  const state: TunStatus = {
    platform: "preview", supported: true, elevated: false, enabled: false,
    device: null, outbound: null, settings: { ...tunDefaults },
  };
  try {
    const value = JSON.parse(window.localStorage.getItem(demoKey) ?? "null");
    if (!validateTun(value, "preview")) state.settings = value;
  } catch { /* Preview also works with storage disabled. */ }
  return state;
}

export function savePreviewTun(value: TunSettings) {
  if (validateTun(value, "preview")) return false;
  try {
    window.localStorage.setItem(demoKey, JSON.stringify(value));
    return true;
  } catch { return false; }
}
