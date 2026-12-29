<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import { Eye, EyeOff, Trash2, X } from "@lucide/vue";
import { Button } from "@/components/ui/button";
import type { Profile } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const emit = defineEmits<{ saved: [] }>();
const dialog = ref<HTMLDialogElement>();
const editing = ref<Profile>();
const name = ref("");
const url = ref("");
const reveal = ref(false);
const error = ref("");
const confirming = ref(false);
const replacement = computed(() => client.profiles.find(item => item.id !== editing.value?.id));

async function open(profile?: Profile) {
  editing.value = profile;
  name.value = profile?.name ?? "";
  url.value = profile?.url ?? "";
  error.value = "";
  reveal.value = false;
  confirming.value = false;
  await nextTick();
  dialog.value?.showModal();
}

async function save() {
  if (client.busy) return;
  const title = name.value.trim();
  const link = url.value.trim();
  if (!title) {
    error.value = "请填写订阅名称";
    return;
  }
  let parsed: URL;
  try {
    parsed = new URL(link);
    if (!["https:", "http:"].includes(parsed.protocol) || !/^https?:\/\//i.test(link)) throw new Error();
  } catch {
    error.value = "请输入完整的 HTTP 或 HTTPS 订阅链接";
    return;
  }
  if (client.profiles.some(item => item.id !== editing.value?.id && new URL(item.url).href === parsed.href)) {
    error.value = "这个订阅链接已经存在";
    return;
  }

  const ok = editing.value ? await client.editProfile(editing.value, title, link) : await client.addProfile(title, link);
  if (ok === false) {
    error.value = client.error;
    return;
  }
  emit("saved");
  dialog.value?.close();
}

async function remove() {
  if (editing.value && await client.removeProfile(editing.value) === false) return;
  dialog.value?.close();
}
defineExpose({ open });
</script>

<template>
  <dialog ref="dialog" class="profile-dialog panel" aria-labelledby="profile-title"
    @close="url = ''; editing = undefined">
    <div class="panel-heading">
      <h2 id="profile-title">{{ confirming ? "删除订阅" : editing ? "编辑订阅" : "添加订阅" }}</h2>
      <button class="icon-btn" aria-label="关闭" @click="dialog?.close()"><X :size="17" /></button>
    </div>

    <template v-if="confirming && editing">
      <p class="my-5 text-sm leading-6 wrap-anywhere">
        确定删除「{{ editing.name }}」及其节点吗？
        <template v-if="editing.id === client.activeProfile?.id">
          {{ replacement ? "将切换到「" + replacement.name + "」。" : "删除后将没有可用节点。" }}
        </template>
      </p>
      <p v-if="client.error" role="alert" class="mb-3 text-sm text-destructive">{{ client.error }}</p>
      <div class="flex justify-end gap-2">
        <Button variant="outline" @click="confirming = false">取消</Button>
        <Button variant="destructive" :disabled="client.busy" @click="remove">确认删除</Button>
      </div>
    </template>

    <form v-else class="mt-4 grid gap-4" @submit.prevent="save" @input="error = ''">
      <label class="form-field">
        订阅名称
        <input v-model="name" autofocus maxlength="48" autocomplete="off" placeholder="例如，日常线路" />
      </label>
      <div class="form-field">
        <label for="subscription-url">订阅链接</label>
        <div class="relative">
          <input id="subscription-url" v-model="url" :type="reveal ? 'text' : 'password'"
            placeholder="https://example.com/subscribe" autocomplete="off" spellcheck="false" />
          <button type="button" class="icon-btn absolute top-1 right-1" :aria-label="reveal ? '隐藏链接' : '显示链接'"
            @click="reveal = !reveal">
            <EyeOff v-if="reveal" :size="16" /><Eye v-else :size="16" />
          </button>
        </div>
      </div>
      <p v-if="error" role="alert" class="text-sm text-destructive">{{ error }}</p>
      <p v-if="client.desktop" class="text-xs leading-5 text-muted-foreground">
        内核将直接请求该链接并导入节点。订阅仅在本次会话中保留，退出应用后清除。
      </p>
      <p v-else class="text-xs leading-5 text-muted-foreground">演示模式使用示例节点，不会请求订阅链接。刷新页面后恢复初始数据。</p>
      <div class="mt-1 flex items-center gap-2">
        <Button v-if="editing" type="button" variant="ghost" class="text-destructive" @click="confirming = true">
          <Trash2 />删除
        </Button>
        <Button type="button" variant="outline" class="ml-auto" @click="dialog?.close()">取消</Button>
        <Button type="submit" :disabled="client.busy">{{ client.busy ? "正在导入…" : editing ? "保存" : "添加" }}</Button>
      </div>
    </form>
  </dialog>
</template>
