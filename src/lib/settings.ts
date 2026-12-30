export const logLevels = {
  debug: "Debug",
  info: "Info",
  warning: "Warning",
  error: "Error",
  silent: "Silent",
} as const;

export interface Settings {
  mixedPort: number;
  httpPort: number;
  socksPort: number;
  ipv6: boolean;
  logLevel: keyof typeof logLevels;
}

export const defaults: Readonly<Settings> = {
  mixedPort: 7890, httpPort: 0, socksPort: 0, ipv6: true, logLevel: "info",
};

export const ports = [
  { key: "mixedPort", label: "Mixed port", hint: "Shared by HTTP and SOCKS5" },
  { key: "httpPort", label: "HTTP port", hint: "Dedicated port. Set to 0 to disable." },
  { key: "socksPort", label: "SOCKS5 port", hint: "Dedicated port. Set to 0 to disable." },
] as const;

export function validateSettings(settings: Settings) {
  const used = new Set<number>();
  for (const { key, label } of ports) {
    const port = settings[key];
    const min = key === "mixedPort" ? 1 : 0;
    if (!Number.isInteger(port) || port < min || port > 65535) {
      return { key, message: label + " must be an integer from " + min + " to 65535" };
    }
    if (port && used.has(port)) return { key, message: "Enabled proxy ports must be unique" };
    used.add(port);
  }
  if (typeof settings.ipv6 !== "boolean" || typeof settings.logLevel !== "string" ||
    !Object.prototype.hasOwnProperty.call(logLevels, settings.logLevel)) {
    return { key: "settings", message: "Invalid IPv6 or log level setting" };
  }
}

export function sameSettings(a: Settings, b: Settings) {
  return ports.every(({ key }) => a[key] === b[key]) && a.ipv6 === b.ipv6 && a.logLevel === b.logLevel;
}

// Browser preview persists only these non-sensitive fields, independently of Tauri.
const demoKey = "mihomo.preview.settings";
export function loadDemoSettings(): Settings {
  try {
    const saved = JSON.parse(window.localStorage.getItem(demoKey) ?? "null");
    if (saved && !validateSettings(saved)) {
      const { mixedPort, httpPort, socksPort, ipv6, logLevel } = saved;
      return { mixedPort, httpPort, socksPort, ipv6, logLevel };
    }
  } catch { /* Storage may be unavailable in private browsing. */ }
  return { ...defaults };
}

export function saveDemoSettings(value: Settings) {
  if (validateSettings(value)) return false;
  try {
    window.localStorage.setItem(demoKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}
