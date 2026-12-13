<template>
  <p v-if="item.body" class="body">{{ item.body }}</p>
  <p v-else class="muted body">No detail — the title is the whole note.</p>
</template>

<script setup lang="ts">
import type { WorkItem } from '../../types/worknotes';

defineProps<{ item: WorkItem; machineName: string }>();
</script>

<style scoped>
.body {
  margin: 0;
  white-space: pre-wrap;
  line-height: 1.5;
}

.muted {
  color: var(--color-text-muted);
  font-size: 0.875rem;
}
</style>
