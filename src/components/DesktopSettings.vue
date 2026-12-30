<script setup lang="ts">
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Field, FieldContent, FieldDescription, FieldError, FieldGroup, FieldLabel } from "@/components/ui/field";
import { Switch } from "@/components/ui/switch";
import { onMounted, onUnmounted, ref } from "vue";
import { ArrowDownToLine, MonitorCog, Power, X } from "@lucide/vue";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

interface Behavior {
  tray: boolean;
  minimize: boolean;
  close: boolean;
  autostart: boolean | null;
}
const options = [
  { key: "minimize", title: "Minimize to tray", icon: ArrowDownToLine, hint: "Hide the window when minimized and keep the core running." },
  {
    key: "close",
    title: "Close to tray",
    icon: X,
    hint: "Keep running in the background when the window closes. Choose Quit Kashton from the tray menu to exit.",
  },
  {
    key: "autostart",
    title: "Launch at login",
    icon: Power,
    hint: "Start in the tray with the window hidden. Enable the system proxy and TUN manually.",
  },
] as const;
type Key = (typeof options)[number]["key"];
const desktop = isTauri();
const previewKey = "mihomo.preview.desktop";
const behavior = ref<Behavior>({ tray: true, minimize: true, close: true, autostart: false });
const pending = ref(desktop);
const error = ref("");
const feedback = ref("");
let unlisten: UnlistenFn | undefined;
let disposed = false;

async function load() {
  try {
    if (desktop) {
      behavior.value = await invoke<Behavior>("desktop_settings");
    } else {
      const data = JSON.parse(window.localStorage.getItem(previewKey) ?? "null");
      if (data && options.every((o) => typeof data[o.key] === "boolean")) behavior.value = { ...data, tray: true };
    }
  } catch {
    error.value = "Unable to read tray settings. Check system permissions.";
  } finally {
    pending.value = false;
  }
}

onMounted(async () => {
  if (desktop) {
    unlisten = await listen<Behavior>("desktop-settings", (event) => {
      behavior.value = event.payload;
      feedback.value = "";
      error.value = "";
    }).catch(() => undefined);
    if (disposed) {
      unlisten?.();
      return;
    }
  }
  await load();
});
onUnmounted(() => {
  disposed = true;
  unlisten?.();
});

async function toggle(key: Key) {
  if (pending.value) return;
  pending.value = true;
  feedback.value = "";
  error.value = "";
  const enabled = !behavior.value[key];
  try {
    if (desktop) {
      behavior.value = await invoke<Behavior>("desktop_settings", { key, enabled });
    } else {
      const next = { ...behavior.value, [key]: enabled };
      window.localStorage.setItem(previewKey, JSON.stringify(next));
      behavior.value = next;
    }
    feedback.value = desktop ? "Settings applied" : "Demo preferences saved";
  } catch (e) {
    error.value = desktop ? String(e) : "Unable to save demo preferences. Check browser storage permissions.";
    if (desktop) await load();
  } finally {
    pending.value = false;
  }
}
</script>

<template>
  <Card aria-label="System tray settings">
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <MonitorCog />
        System tray
      </CardTitle>
      <CardDescription>On macOS, click the menu bar icon. On Windows, click the tray icon to show Kashton or right-click to open the menu.</CardDescription>
      <CardDescription v-if="!desktop">The preview simulates these settings without creating a tray icon or changing login items.</CardDescription>
      <FieldError v-else-if="!behavior.tray">Tray unavailable. The window will use the system defaults for minimizing and closing.</FieldError>
    </CardHeader>
    <CardContent>
      <FieldGroup>
        <Field v-for="option in options" :key="option.key" orientation="horizontal">
          <FieldContent>
            <FieldLabel :for="option.key">
              <component :is="option.icon" />
              {{ option.title }}
            </FieldLabel>
            <FieldDescription :id="'tray-' + option.key">{{ option.hint }}</FieldDescription>
          </FieldContent>
          <Switch
            :id="option.key"
            :aria-describedby="'tray-' + option.key"
            :model-value="!!behavior[option.key]"
            :disabled="pending || (option.key === 'autostart' ? behavior.autostart === null : !behavior.tray)"
            @update:model-value="toggle(option.key)"
          />
        </Field>
        <FieldError v-if="error || behavior.autostart === null">
          {{ error || "Unable to read login items. Check system permissions." }}
        </FieldError>
        <FieldDescription v-else-if="pending || feedback" role="status">
          {{ pending ? "Syncing settings…" : feedback }}
        </FieldDescription>
      </FieldGroup>
    </CardContent>
  </Card>
</template>
