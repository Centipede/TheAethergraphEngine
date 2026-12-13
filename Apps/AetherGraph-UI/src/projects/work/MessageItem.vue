<template>
  <p v-if="item.body" class="body">{{ item.body }}</p>

  <p v-if="unacknowledged" class="hint muted">
    Ticking this off is how you say you have read it.
  </p>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import type { WorkItem } from '../../types/worknotes';

const props = defineProps<{ item: WorkItem; machineName: string }>();

/**
 * A message is done once it has been read and acknowledged, so an open one
 * written by somebody else is still waiting on the reader. One written by the
 * person reading it needs no such prompt.
 */
const unacknowledged = computed(
    () => props.item.status === 'open' && props.item.author.by === 'agent',
);
</script>

<style scoped>
.body {
  margin: 0;
  white-space: pre-wrap;
  line-height: 1.5;
}

.hint {
  margin: 0.5rem 0 0;
  font-size: 0.8125rem;
}

.muted {
  color: var(--color-text-muted);
}
</style>
