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
const delay = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

export const useUpdatesStore = defineStore("updates", () => {
  const desktop = isTauri();
  const current = ref(desktop ? "" : "0.1.0");
  const release = ref<Release>();
  const automatic = ref(true);
  const hasToken = ref(false);
  const checked = ref("");
  const error = ref("");
  const phase = ref<"idle" | "access" | "checking" | "downloading" | "installing">("idle");
  const busy = computed(() => phase.value !== "idle");
  const received = ref(0);
  const percent = computed(() => release.value?.size ? Math.min(100, Math.floor(100 * received.value / release.value.size)) : 0);
  const ready = ref(false);
  const available = computed(() => !!release.value?.available);
  let timer: number | undefined;
  try {
    automatic.value = localStorage.getItem(preference) !== "off";
  } catch { /* Storage may be disabled. */ }

  async function check() {
    if (busy.value || ready.value) return;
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
      checked.value = new Date().toLocaleString("en-US");
    } catch (e) {
      error.value = String(e);
    } finally {
      phase.value = "idle";
    }
  }

  async function start() {
    if (!desktop || timer !== undefined) return;
    const autoCheck = () => { if (automatic.value) void check(); };
    timer = window.setInterval(autoCheck, 6 * 60 * 60 * 1000);
    current.value = await getVersion().catch(() => "");
    autoCheck();
  }
  onScopeDispose(() => window.clearInterval(timer));

  function setAutomatic(enabled: boolean) {
    try {
      localStorage.setItem(preference, enabled ? "on" : "off");
      automatic.value = enabled;
      if (enabled && desktop) void check();
    } catch {
      error.value = "Unable to save the update preference.";
    }
  }

  async function access(token?: string) {
    if (!desktop || (token !== undefined && busy.value)) return;
    if (token !== undefined) phase.value = "access";
    try {
      hasToken.value = await invoke<boolean>("update_access", { token: token ?? null });
      if (token !== undefined) error.value = "";
    } catch (e) {
      error.value = String(e);
      return;
    } finally {
      if (token !== undefined) phase.value = "idle";
    }
    if (token && !ready.value) await check();
  }

  async function download() {
    const next = release.value;
    if (!next?.available || !next.size || busy.value || ready.value) return;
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
      error.value = String(e);
    } finally {
      phase.value = "idle";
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
  }

  return { desktop, current, release, automatic, hasToken, checked, error, phase, busy, received, percent, ready,
    available, start, setAutomatic, access, check, download, install };
});
