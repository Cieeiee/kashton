<script setup lang="ts">
import { Button } from "@/components/ui/button";
import { Dialog, DialogDescription, DialogHeader, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { Field, FieldDescription, FieldError, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { computed, nextTick, ref, watch } from "vue";
import { Eye, EyeOff, Trash2 } from "@lucide/vue";
import type { Profile } from "@/stores/demo";
import { useClientStore } from "@/stores/client";

const client = useClientStore();
const emit = defineEmits<{ saved: [] }>();
const visible = ref(false);
const editing = ref<Profile>();
const name = ref("");
const url = ref("");
const reveal = ref(false);
const error = ref("");
const confirming = ref(false);
watch(visible, (open) => {
  if (!open) {
    url.value = "";
    editing.value = undefined;
  }
});
const replacement = computed(() => client.profiles.find((item) => item.id !== editing.value?.id));

async function open(profile?: Profile) {
  editing.value = profile;
  name.value = profile?.name ?? "";
  url.value = profile?.url ?? "";
  error.value = "";
  reveal.value = false;
  confirming.value = false;
  await nextTick();
  visible.value = true;
}

async function save() {
  if (client.busy) return;
  const title = name.value.trim();
  const link = url.value.trim();
  if (!title) {
    error.value = "Enter a subscription name";
    return;
  }
  let parsed: URL;
  try {
    parsed = new URL(link);
    if (!["https:", "http:"].includes(parsed.protocol) || !/^https?:\/\//i.test(link)) throw new Error();
  } catch {
    error.value = "Enter a complete HTTP or HTTPS subscription URL";
    return;
  }
  if (client.profiles.some((item) => item.id !== editing.value?.id && new URL(item.url).href === parsed.href)) {
    error.value = "This subscription URL already exists";
    return;
  }

  const ok = editing.value ? await client.editProfile(editing.value, title, link) : await client.addProfile(title, link);
  if (ok === false) {
    error.value = client.error;
    return;
  }
  emit("saved");
  visible.value = false;
}

async function remove() {
  if (editing.value && (await client.removeProfile(editing.value)) === false) return;
  visible.value = false;
}
defineExpose({ open });
</script>

<template>
  <Dialog v-model:open="visible">
    <DialogContent class="max-h-10/12 overflow-y-auto">
      <DialogHeader>
        <DialogTitle>{{ confirming ? "Delete subscription" : editing ? "Edit subscription" : "Add subscription" }}</DialogTitle>
        <DialogDescription class="sr-only">Manage the subscription name and URL</DialogDescription>
      </DialogHeader>
      <template v-if="confirming && editing">
        <p class="my-5 text-sm leading-6 wrap-anywhere">
          Delete “{{ editing.name }}” and its nodes, groups and rules?
          <template v-if="editing.id === client.activeProfile?.id">
            {{ replacement ? "Switch to “" + replacement.name + "”." : "No nodes will remain after deletion." }}
          </template>
        </p>
        <FieldError v-if="client.error">{{ client.error }}</FieldError>
        <div class="flex justify-end gap-2">
          <Button variant="outline" @click="confirming = false">Cancel</Button>
          <Button variant="destructive" :disabled="client.busy" @click="remove">Confirm deletion</Button>
        </div>
      </template>

      <form v-else class="grid grid-cols-1 gap-4" @submit.prevent="save" @input="error = ''">
        <Field>
          <FieldLabel for="subscription-name">Subscription name</FieldLabel>
          <Input id="subscription-name" v-model="name" maxlength="48" autocomplete="off" placeholder="Example: Everyday" />
        </Field>
        <Field>
          <FieldLabel for="subscription-url">Subscription URL</FieldLabel>
          <div class="flex gap-2">
            <Input
              id="subscription-url"
              v-model="url"
              :type="reveal ? 'text' : 'password'"
              :readonly="client.desktop && !client.running"
              placeholder="https://example.com/subscribe"
              autocomplete="off"
              spellcheck="false"
            />
            <Button
              type="button"
              variant="outline"
              size="icon"
              :aria-label="reveal ? 'Hide URL' : 'Show URL'"
              @click="reveal = !reveal"
            >
              <EyeOff v-if="reveal" :size="16" />
              <Eye v-else :size="16" />
            </Button>
          </div>
        </Field>
        <FieldError v-if="error">{{ error }}</FieldError>
        <FieldDescription v-if="client.desktop && !client.running">
          The core is stopped. You can rename or delete subscriptions. Start the core to change the URL.
        </FieldDescription>
        <FieldDescription v-else-if="client.desktop">
          Importing or updating fetches linked providers and rule sets, including groups and sub-rules. Only use trusted subscriptions, as they can reroute traffic. URLs and subscription data are stored locally in plain text.
        </FieldDescription>
        <FieldDescription v-else>Demo mode uses sample nodes and never requests this URL. Reload to reset the demo.</FieldDescription>
        <div class="mt-1 flex items-center gap-2">
          <Button v-if="editing" type="button" variant="destructive" @click="confirming = true">
            <Trash2 />
            Delete
          </Button>
          <Button type="button" variant="outline" class="ml-auto" @click="visible = false">Cancel</Button>
          <Button type="submit" :disabled="client.busy">{{ client.busy ? "Importing…" : editing ? "Save" : "Add" }}</Button>
        </div>
      </form>
    </DialogContent>
  </Dialog>
</template>
