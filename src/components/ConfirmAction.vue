<script setup lang="ts">
import { ref } from "vue";
import { Button } from "@/components/ui/button";

defineProps<{ title: string; action: string }>();
const emit = defineEmits<{ confirm: [] }>();
const dialog = ref<HTMLDialogElement>();
defineExpose({ open: () => dialog.value?.showModal() });
</script>

<template>
  <dialog ref="dialog" :aria-label="title" class="panel activity-dialog">
    <h2>{{ title }}</h2>
    <p class="my-4 text-sm leading-6 text-muted-foreground"><slot /></p>
    <div class="flex justify-end gap-2">
      <Button variant="outline" autofocus @click="dialog?.close()">取消</Button>
      <Button variant="destructive" @click="emit('confirm'); dialog?.close()">{{ action }}</Button>
    </div>
  </dialog>
</template>
