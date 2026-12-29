<script setup lang="ts">
import { onMounted, ref } from "vue";
import { RouterLink, RouterView, useRoute } from "vue-router";
import { getVersion } from "@tauri-apps/api/app";
import { isTauri } from "@tauri-apps/api/core";
import { Power, Info, X, Globe2, ShieldCheck } from "@lucide/vue";
import SidebarTraffic from "@/components/SidebarTraffic.vue";
import { navigation } from "@/router";
import { Button } from "@/components/ui/button";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const route = useRoute();
const powerLabel = () => (client.running ? "停止" : "启动") + (client.desktop ? "内核" : "演示");
const switches = [
  { key: "systemProxy", name: "系统代理", icon: Globe2 },
  { key: "tun", name: "TUN 模式", icon: ShieldCheck },
] as const;
const about = ref<HTMLDialogElement>();
const runtime = ref(isTauri() ? "桌面端" : "浏览器预览");
onMounted(async () => {
  if (isTauri()) {
    try { runtime.value = `v${await getVersion()}`; }
    catch { runtime.value = "版本未知"; }
  }
});
</script>

<template>
  <div class="shell">
    <aside class="sidebar">
      <div class="brand">
        <img src="/mark.svg" alt="Mihomo" width="38" height="38" />
        <span aria-hidden="true">Mihomo</span>
      </div>
      <nav aria-label="主导航">
        <RouterLink v-for="item in navigation" :key="item.path" :to="item.path"
          :title="item.title" :aria-label="item.title" class="nav-link">
          <component :is="item.icon" :size="19" />
          <span>{{ item.title }}</span>
        </RouterLink>
      </nav>
      <section aria-label="网络控制" class="network-tools">
        <SidebarTraffic />
        <button v-for="item in switches" :key="item.key" type="button" role="switch"
          class="sidebar-switch" :title="client.desktop ? item.name + '暂未接入' : item.name" :aria-label="item.name"
          :disabled="client.desktop" :aria-checked="!client.desktop && client[item.key]"
          @click="!client.desktop && client.toggleProxy(item.key)">
          <component :is="item.icon" :size="16" />
          <span>{{ item.name }}</span>
          <i aria-hidden="true"></i>
        </button>
      </section>
      <div class="sidebar-footer">{{ runtime }}</div>
    </aside>

    <main class="workspace">
      <header class="page-bar">
        <h1>{{ route.meta.title }}</h1>
        <button type="button" class="demo-label" @click="about?.showModal()">
          {{ client.desktop ? client.version || "Mihomo" : "演示模式" }} <Info :size="13" />
        </button>
        <div class="ml-auto flex items-center gap-3">
          <span class="run-label" role="status">
            <i :class="{ online: client.running }"></i>{{ client.busy ? '处理中' : client.running ? '运行中' : '已停止' }}
          </span>
          <button type="button" class="icon-btn power" :class="{ stopped: !client.running }"
            :disabled="client.busy" :title="powerLabel()" :aria-label="powerLabel()"
            @click="client.toggleRunning">
            <Power :size="17" />
          </button>
        </div>
      </header>
      <p v-if="client.error" role="alert" class="mb-3 text-sm text-destructive">{{ client.error }}</p>
      <RouterView />
    </main>
    <dialog ref="about" class="m-auto w-80 rounded-lg border bg-card p-6 text-foreground shadow-sm backdrop:bg-black/30">
      <div class="flex items-center justify-between">
        <h2>{{ client.desktop ? "Mihomo 内核" : "演示模式" }}</h2>
        <Button variant="ghost" size="icon-sm" aria-label="关闭" @click="about?.close()"><X /></Button>
      </div>
      <p v-if="client.desktop" class="mt-3 text-sm leading-6 text-muted-foreground">
        {{ client.running ? "HTTP / SOCKS5 代理地址为 127.0.0.1:" + client.port + "。" : "内核已停止。" }}
        仅处理发往此端口的请求。系统代理和 TUN 暂未接入。
      </p>
      <p v-else class="mt-3 text-sm leading-6 text-muted-foreground">
        浏览器预览未连接内核。流量、节点和连接均为示例，开关仅模拟本次会话，不会更改系统网络设置。
      </p>
    </dialog>
  </div>
</template>
