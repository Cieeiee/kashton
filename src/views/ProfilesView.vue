<script setup lang="ts">
import { formatCount } from "@/lib/utils";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { FieldDescription, FieldTitle } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { Separator } from "@/components/ui/separator";
import { computed, onMounted, onUnmounted, ref } from "vue";
import { Check, Link2, MountainSnow, Pencil, Plus, RefreshCw, Waves, Wind } from "@lucide/vue";
import ProfileDialog from "@/components/ProfileDialog.vue";
import type { Profile } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const icons = { mountain: MountainSnow, waves: Waves, wind: Wind, link: Link2 };
const client = useClientStore();
const disabled = computed(() => client.busy || (client.desktop && !client.running));
const editor = ref<InstanceType<typeof ProfileDialog>>();
const search = ref("");
const visible = computed(() =>
  client.profiles.filter((item) => item.name.toLowerCase().includes(search.value.trim().toLowerCase())),
);
const now = ref(Date.now());
const updated = ref<number | "all">();
let clock: number;
let feedback: number;
onMounted(() => {
  clock = window.setInterval(() => {
    now.value = Date.now();
  }, 60_000);
});
onUnmounted(() => {
  window.clearInterval(clock);
  window.clearTimeout(feedback);
});

async function refresh(profile?: Profile) {
  if ((await client.refreshProfiles(profile)) === false) return;
  now.value = Date.now();
  updated.value = profile?.id ?? "all";
  window.clearTimeout(feedback);
  feedback = window.setTimeout(() => {
    updated.value = undefined;
  }, 1800);
}

function lastUpdate(timestamp: number) {
  const minutes = Math.floor((now.value - timestamp) / 60_000);
  if (minutes < 1) return "Updated just now";
  if (minutes < 60) return minutes + " min ago";
  if (minutes < 1440) return Math.floor(minutes / 60) + " hr ago";
  return formatCount(Math.floor(minutes / 1440), "day") + " ago";
}

const date = new Intl.DateTimeFormat("en-US", { year: "numeric", month: "short", day: "2-digit" });
const daysLeft = (timestamp: number) => Math.ceil((timestamp - now.value) / 86_400_000);
</script>

<template>
  <section class="grid grid-cols-1 gap-4" aria-label="Manage subscriptions">
    <div class="flex flex-wrap items-center gap-3">
      <Input
        class="min-w-0 max-w-xs flex-1 basis-40"
        v-model="search"
        type="search"
        placeholder="Search subscriptions"
        aria-label="Search subscriptions"
      />
      <div class="ml-auto flex flex-wrap gap-2">
        <Button size="sm" variant="outline" :disabled="disabled || !client.profiles.length" @click="refresh()">
          <Check v-if="updated === 'all'" />
          <RefreshCw v-else />
          {{ updated === "all" ? "Updated" : "Update all" }}
        </Button>
        <Button size="sm" :disabled="disabled" @click="editor?.open()">
          <Plus />
          Add subscription
        </Button>
      </div>
    </div>

    <Card>
      <CardHeader>
        <CardTitle>Subscriptions · {{ visible.length }}</CardTitle>
      </CardHeader>
      <CardContent class="grid grid-cols-1 gap-4">
        <template v-for="(item, index) in visible" :key="item.id">
          <Separator v-if="index" />
          <article class="grid items-center gap-4 sm:grid-cols-2 xl:grid-cols-4" :aria-label="item.name">
            <div class="flex items-center gap-3">
              <component :is="icons[item.icon]" class="shrink-0" />
              <div class="min-w-0">
                <FieldTitle class="truncate" :title="item.name">{{ item.name }}</FieldTitle>
                <FieldDescription v-if="!item.updatedAt">Saved locally</FieldDescription>
                <FieldDescription v-else :title="new Date(item.updatedAt).toLocaleString('en-US')">
                  {{ formatCount(item.nodes.length, "node") }} · {{ lastUpdate(item.updatedAt) }}
                </FieldDescription>
                <FieldDescription v-if="item.groupCount || item.ruleCount">
                  {{ formatCount(item.groupCount ?? 0, "group") }} · {{ formatCount(item.ruleCount ?? 0, "rule") }}
                </FieldDescription>
                <FieldDescription
                  v-if="item.providerCount || item.ruleProviderNames?.length || Object.keys(item.subRules ?? {}).length"
                  class="flex flex-wrap gap-x-2"
                >
                  <span v-if="item.providerCount">{{ formatCount(item.providerCount, "provider") }}</span>
                  <span v-if="item.ruleProviderNames?.length">{{ formatCount(item.ruleProviderNames.length, "rule set") }}</span>
                  <span v-if="Object.keys(item.subRules ?? {}).length">
                    {{ formatCount(Object.keys(item.subRules ?? {}).length, "sub-rule group") }}
                  </span>
                </FieldDescription>
              </div>
            </div>

            <div class="grid gap-2 text-sm">
              <template v-if="item.quota">
                <div class="flex flex-wrap justify-between gap-2">
                  <span>{{ item.quota.used }} / {{ item.quota.total }} GB</span>
                  <Badge :variant="item.quota.used / item.quota.total >= 0.8 ? 'destructive' : 'secondary'">
                    {{ Math.round((item.quota.used / item.quota.total) * 100) }}%
                  </Badge>
                </div>
                <Progress :model-value="Math.min(100, (item.quota.used / item.quota.total) * 100)" aria-label="Data used" />
              </template>
              <FieldDescription v-else>Usage unavailable</FieldDescription>
            </div>

            <div class="flex flex-wrap gap-2 text-sm">
              <template v-if="item.expiresAt">
                <time>{{ date.format(item.expiresAt) }}</time>
                <Badge :variant="daysLeft(item.expiresAt) <= 7 ? 'destructive' : 'outline'">
                  {{ daysLeft(item.expiresAt) > 0 ? formatCount(daysLeft(item.expiresAt), "day") + " left" : "Expired" }}
                </Badge>
              </template>
              <FieldDescription v-else>No expiry date</FieldDescription>
            </div>

            <div class="flex flex-wrap items-center gap-2 xl:justify-end">
              <Badge v-if="client.activeProfile?.id === item.id">
                <Check />
                Active
              </Badge>
              <Button
                v-else
                size="xs"
                variant="outline"
                :aria-label="'Use ' + item.name"
                :disabled="disabled"
                @click="client.activateProfile(item)"
              >
                Use
              </Button>
              <Button
                type="button"
                size="icon-sm"
                variant="ghost"
                title="Update subscription"
                :aria-label="'Update ' + item.name"
                :disabled="disabled"
                @click="refresh(item)"
              >
                <Check v-if="updated === item.id || updated === 'all'" :size="16" />
                <RefreshCw v-else :size="15" />
              </Button>
              <Button
                type="button"
                size="icon-sm"
                variant="ghost"
                title="Edit subscription"
                :aria-label="'Edit ' + item.name"
                :disabled="client.busy"
                @click="editor?.open(item)"
              >
                <Pencil :size="15" />
              </Button>
            </div>
          </article>
        </template>

        <p v-if="!visible.length" class="py-4 text-center">
          {{ client.profiles.length ? "No matching subscriptions" : "No subscriptions" }}
          <Button v-if="client.profiles.length" variant="link" @click="search = ''">Clear search</Button>
          <Button v-else variant="link" :disabled="disabled" @click="editor?.open()">Add subscription</Button>
        </p>
      </CardContent>
    </Card>
    <ProfileDialog ref="editor" @saved="search = ''" />
  </section>
</template>
