<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { Check, Link2, MountainSnow, Pencil, Plus, RefreshCw, Search, Waves, Wind } from "@lucide/vue";
import { Button } from "@/components/ui/button";
import ProfileDialog from "@/components/ProfileDialog.vue";
import type { Profile } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const icons = { mountain: MountainSnow, waves: Waves, wind: Wind, link: Link2 };
const client = useClientStore();
const disabled = computed(() => client.busy || (client.desktop && !client.running));
const editor = ref<InstanceType<typeof ProfileDialog>>();
const search = ref("");
const visible = computed(() => client.profiles.filter(item =>
  item.name.toLowerCase().includes(search.value.trim().toLowerCase())));
const now = ref(Date.now());
const updated = ref<number | "all">();
let clock: number;
let feedback: number;
onMounted(() => { clock = window.setInterval(() => { now.value = Date.now(); }, 60_000); });
onUnmounted(() => {
  window.clearInterval(clock);
  window.clearTimeout(feedback);
});

async function refresh(profile?: Profile) {
  if (await client.refreshProfiles(profile) === false) return;
  now.value = Date.now();
  updated.value = profile?.id ?? "all";
  window.clearTimeout(feedback);
  feedback = window.setTimeout(() => { updated.value = undefined; }, 1800);
}

function lastUpdate(timestamp: number) {
  const minutes = Math.floor((now.value - timestamp) / 60_000);
  if (minutes < 1) return "刚刚更新";
  if (minutes < 60) return minutes + " 分钟前更新";
  if (minutes < 1440) return Math.floor(minutes / 60) + " 小时前更新";
  return Math.floor(minutes / 1440) + " 天前更新";
}

const date = new Intl.DateTimeFormat("sv-SE", { year: "numeric", month: "2-digit", day: "2-digit" });
const daysLeft = (timestamp: number) => Math.ceil((timestamp - now.value) / 86_400_000);
</script>

<template>
  <section class="profiles" aria-label="订阅管理">
    <div class="list-toolbar">
      <label class="list-search">
        <Search :size="15" />
        <input v-model="search" type="search" placeholder="搜索订阅" aria-label="搜索订阅" />
      </label>
      <div class="flex gap-2">
        <Button size="sm" variant="outline" :disabled="disabled || !client.profiles.length" @click="refresh()">
          <Check v-if="updated === 'all'" /><RefreshCw v-else />
          {{ updated === "all" ? "已更新" : "全部更新" }}
        </Button>
        <Button size="sm" :disabled="disabled" @click="editor?.open()"><Plus />添加订阅</Button>
      </div>
    </div>

    <div class="data-list">
      <div class="profile-grid list-heading" aria-hidden="true">
        <span>订阅 · {{ visible.length }}</span>
        <span>流量用量</span>
        <span>到期时间</span>
        <span class="text-right">操作</span>
      </div>

      <article v-for="item in visible" :key="item.id" class="profile-grid profile-row"
        :class="{ active: client.activeProfile?.id === item.id }" :aria-label="item.name">
        <div class="profile-identity">
          <span class="profile-icon" :class="item.icon"><component :is="icons[item.icon]" :size="21" /></span>
          <div class="min-w-0">
            <h2 class="profile-name" :title="item.name">{{ item.name }}</h2>
            <p class="profile-note" :title="new Date(item.updatedAt).toLocaleString('zh-CN')">
              {{ item.nodes.length }} 个节点 · {{ lastUpdate(item.updatedAt) }}
            </p>
          </div>
        </div>

        <div class="profile-quota">
          <template v-if="item.quota">
            <div class="quota-label">
              <span>{{ item.quota.used }} <span class="text-muted-foreground">/ {{ item.quota.total }} GB</span></span>
              <span>{{ Math.round(item.quota.used / item.quota.total * 100) }}%</span>
            </div>
            <progress :value="item.quota.used" :max="item.quota.total" aria-label="已用流量"
              :class="{ warning: item.quota.used / item.quota.total >= 0.8 }" />
          </template>
          <span v-else class="text-muted-foreground">暂无用量</span>
        </div>

        <div class="profile-expiry">
          <template v-if="item.expiresAt">
            <time>{{ date.format(item.expiresAt) }}</time>
            <p class="profile-note" :class="{ warning: daysLeft(item.expiresAt) <= 7 }">
              {{ daysLeft(item.expiresAt) > 0 ? "剩余 " + daysLeft(item.expiresAt) + " 天" : "已到期" }}
            </p>
          </template>
          <span v-else class="text-muted-foreground">暂无到期信息</span>
        </div>

        <div class="profile-actions">
          <span v-if="client.activeProfile?.id === item.id" class="active-label"><Check :size="14" />使用中</span>
          <Button v-else size="xs" variant="outline" :aria-label="'使用 ' + item.name"
            :disabled="disabled" @click="client.activateProfile(item)">使用</Button>
          <button type="button" class="icon-btn" title="更新订阅" :aria-label="'更新 ' + item.name" :disabled="disabled" @click="refresh(item)">
            <Check v-if="updated === item.id || updated === 'all'" :size="16" class="text-primary" />
            <RefreshCw v-else :size="15" />
          </button>
          <button type="button" class="icon-btn" title="编辑订阅" :aria-label="'编辑 ' + item.name" :disabled="disabled" @click="editor?.open(item)">
            <Pencil :size="15" />
          </button>
        </div>
      </article>

      <p v-if="!visible.length" class="empty-list">
        {{ client.profiles.length ? "没有匹配的订阅" : "暂无订阅" }}
        <button v-if="client.profiles.length" class="ml-2 text-primary underline" @click="search = ''">清除搜索</button>
        <button v-else class="ml-2 text-primary underline" :disabled="disabled" @click="editor?.open()">添加订阅</button>
      </p>
    </div>
    <ProfileDialog ref="editor" @saved="search = ''" />
  </section>
</template>

<style src="@/assets/profiles.css"></style>
