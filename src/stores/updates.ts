import { getVersion } from "@tauri-apps/api/app";
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { defineStore } from "pinia";
import { computed, onScopeDispose, ref } from "vue";

interface Release {
  version: string;
  available: boolean;
  notes: string;
  published: string | null;
  size: number | null;
}

const preference = "kashton.updates.automatic";
const cacheKey = "kashton.updates.cache";
const minute = 60_000;
const interval = 6 * 60 * minute;
const maxWait = 24 * 60 * minute;
const delay = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

export const useUpdatesStore = defineStore("updates", () => {
  const desktop = isTauri();
  const current = ref(desktop ? "" : "0.1.0");
  const release = ref<Release>();
  const automatic = ref(true);
  const checkedAt = ref(0);
  const checked = computed(() => checkedAt.value ? new Date(checkedAt.value).toLocaleString("en-US") : "");
  const limitedUntil = ref(0);
  const retryTime = computed(() => limitedUntil.value ? new Date(limitedUntil.value).toLocaleString("en-US") : "");
  const cooling = ref(false);
  const error = ref("");
  const phase = ref<"idle" | "checking" | "downloading" | "installing">("idle");
  const busy = computed(() => phase.value !== "idle");
  const received = ref(0);
  const percent = computed(() => release.value?.size ? Math.min(100, Math.floor(100 * received.value / release.value.size)) : 0);
  const ready = ref(false);
  const available = computed(() => !!release.value?.available);
  let timer: number | undefined;
  let started = false;
  let initialized = false;
  let failures = 0;
  let nextCheck = 0;
  try {
    automatic.value = localStorage.getItem(preference) !== "off";
  } catch { /* Storage may be disabled. */ }

  // Cache display data only. The native updater retains control of the package and signature.
  function persist() {
    if (!desktop || !current.value) return;
    try {
      localStorage.setItem(cacheKey, JSON.stringify({
        current: current.value, release: release.value, checkedAt: checkedAt.value,
        failures, nextCheck, limitedUntil: limitedUntil.value,
      }));
    } catch { /* Keep the in-memory schedule when storage is unavailable. */ }
  }

  function restore() {
    try {
      const cache = JSON.parse(localStorage.getItem(cacheKey) ?? "null");
      const now = Date.now();
      if (!cache || !current.value || cache.current !== current.value ||
          !Number.isSafeInteger(cache.checkedAt) || cache.checkedAt < 0 || cache.checkedAt > now ||
          !Number.isSafeInteger(cache.nextCheck) || cache.nextCheck > now + maxWait ||
          !Number.isSafeInteger(cache.limitedUntil) || cache.limitedUntil > now + maxWait ||
          !Number.isInteger(cache.failures) || cache.failures < 0 || cache.failures > 6) return;
      if (cache.checkedAt) {
        const item = cache.release;
        if (typeof item?.version !== "string" || typeof item.available !== "boolean" ||
            typeof item.notes !== "string" || !(item.size === null || Number.isSafeInteger(item.size)) ||
            !(item.published === null || typeof item.published === "string")) return;
        release.value = item;
        checkedAt.value = cache.checkedAt;
      }
      failures = cache.failures;
      nextCheck = cache.nextCheck;
      limitedUntil.value = cache.limitedUntil;
    } catch { /* Discard an unreadable cache. */ }
  }

  function schedule() {
    window.clearTimeout(timer);
    if (!desktop || !initialized || busy.value || ready.value) return;
    const now = Date.now();
    if (limitedUntil.value <= now) limitedUntil.value = 0;
    const manualAt = Math.max(limitedUntil.value, checkedAt.value + minute);
    cooling.value = manualAt > now;
    if (cooling.value) {
      timer = window.setTimeout(schedule, manualAt - now);
    } else if (automatic.value) {
      if (nextCheck <= now) void check();
      else timer = window.setTimeout(schedule, nextCheck - now);
    }
  }

  function failed(e: unknown, operation: "check" | "download") {
    const now = Date.now();
    const backoff = now + Math.min(interval, 15 * minute * 2 ** failures);
    if (e && typeof e === "object" && "rateLimited" in e && e.rateLimited === true) {
      const { retryAfter, reset } = e as { retryAfter?: string; reset?: string };
      const after = retryAfter && /^\d+$/.test(retryAfter)
        ? now + Number(retryAfter) * 1000 : Date.parse(retryAfter || "");
      const until = Math.max(after || 0, Number(reset) * 1000 || 0);
      limitedUntil.value = until > now ? Math.min(until, now + maxWait) : backoff;
      nextCheck = limitedUntil.value;
    } else {
      error.value = String(e);
      if (operation === "download") return;
      nextCheck = backoff;
    }
    failures = Math.min(6, failures + 1);
    persist();
  }

  async function check() {
    if (busy.value || ready.value || cooling.value || (desktop && !initialized)) return;
    phase.value = "checking";
    error.value = "";
    try {
      if (desktop) {
        release.value = await invoke<Release>("check_app_update");
      } else {
        await delay(350);
        release.value = {
          version: "0.1.1", available: current.value !== "0.1.1", size: 52428800, published: null,
          notes: "Sample release\n\n• Check for new Kashton versions on startup.\n• Verify the signed package before installation.",
        };
      }
      checkedAt.value = Date.now();
      failures = 0;
      nextCheck = checkedAt.value + interval;
      persist();
    } catch (e) {
      failed(e, "check");
    } finally {
      phase.value = "idle";
      schedule();
    }
  }

  async function start() {
    if (!desktop || started) return;
    started = true;
    current.value = await getVersion().catch(() => "");
    if (!started) return;
    restore();
    initialized = true;
    schedule();
  }
  onScopeDispose(() => {
    started = false;
    initialized = false;
    window.clearTimeout(timer);
  });

  function setAutomatic(enabled: boolean) {
    try {
      localStorage.setItem(preference, enabled ? "on" : "off");
      automatic.value = enabled;
      schedule();
    } catch {
      error.value = "Unable to save the update preference.";
    }
  }

  async function download() {
    const next = release.value;
    if (!next?.available || !next.size || limitedUntil.value || busy.value || ready.value) return;
    phase.value = "downloading";
    received.value = 0;
    error.value = "";
    try {
      if (desktop) {
        const progress = new Channel<number>();
        progress.onmessage = bytes => { received.value = bytes; };
        await invoke("download_app_update", { version: next.version, progress });
      } else {
        for (let i = 1; i <= 20; i++) {
          await delay(60);
          received.value = next.size * i / 20;
        }
      }
      ready.value = true;
    } catch (e) {
      failed(e, "download");
    } finally {
      phase.value = "idle";
      schedule();
    }
  }

  async function install() {
    if (busy.value || !ready.value || !release.value) return;
    phase.value = "installing";
    error.value = "";
    try {
      if (desktop) {
        await invoke("install_app_update", { version: release.value.version });
        return; // The installed application will restart.
      }
      await delay(400);
      current.value = release.value.version;
      release.value.available = false;
    } catch (e) {
      error.value = String(e);
    }
    ready.value = false;
    phase.value = "idle";
    schedule();
  }

  return { desktop, current, release, automatic, cooling, retryTime, checked, error, phase, busy, received, percent, ready,
    available, start, setAutomatic, check, download, install };
});
