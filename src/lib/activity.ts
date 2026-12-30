// Local fixtures only. All addresses are loopback, private or documentation examples.
const sessions = [
  { host: "media.example.org", port: 443, protocol: "TCP", process: "Browser", elapsed: 403, down: 0.51, up: 0.02 },
  { host: "sync.example.net", port: 443, protocol: "TCP", process: "Cloud sync", elapsed: 325, down: 0.19, up: 0.76 },
  { host: "example.net", port: 443, protocol: "UDP", process: "Video call", elapsed: 258, down: 0.14, up: 0.14 },
  { host: "example.org", port: 443, protocol: "TCP", process: "Browser", elapsed: 129, down: 0.08, up: 0.03 },
  { host: "192.168.0.18", port: 445, protocol: "TCP", process: "File sharing", elapsed: 94, down: 0.05, up: 0.025 },
  { host: "api.example.com", port: 443, protocol: "TCP", process: "Code editor", elapsed: 72, down: 0.02, up: 0.02 },
  { host: "localhost", port: 8416, protocol: "TCP", process: "Browser", elapsed: 48, down: 0.009, up: 0.004 },
  { host: "192.168.0.1", port: 53, protocol: "UDP", process: "System service", elapsed: 6, down: 0.001, up: 0.001 },
];

export function createConnections(time: number, initial = false) {
  return sessions.map(({ elapsed, ...session }, index) => ({
    ...session,
    id: String(index + 1),
    source: "127.0.0.1:" + (53001 + index),
    startedAt: initial ? time - elapsed : time,
  }));
}

export const levels = { debug: "Debug", info: "Info", warn: "Warning", error: "Error" } as const;
export type LogLevel = keyof typeof levels;
export interface LogEntry {
  id: number;
  time: string;
  level: LogLevel;
  source: string;
  message: string;
}

export const speedUnit = "MB/s";

export function formatRate(value: number) {
  return value.toFixed(value >= 100 ? 1 : 2);
}

export function duration(seconds: number) {
  const parts = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60];
  return parts.map(value => String(value).padStart(2, "0")).join(":");
}
