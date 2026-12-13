<template>
  <p v-if="item.body" class="body">{{ item.body }}</p>

  <!-- The crop is the question, so it is shown without being asked for. -->
  <WorkItemCrop
      v-for="id in item.target.element_ids"
      :key="id"
      :machine-name="machineName"
      :stem="stem"
      :element-id="id"
      :max-width="360"
      :max-height="160"
  />

  <p v-if="item.excerpt" class="excerpt">
    Read at the time as “{{ item.excerpt }}” — which is what is being doubted.
  </p>

  <p v-if="answered" class="answered">
    <sl-icon name="check2"></sl-icon>
    Answered below. Tick the item off once the page has been corrected.
  </p>
  <p v-else class="prompt muted">
    Reply with what it says, exactly as printed. If it genuinely cannot be read, say so:
    a guess that reads well is worse than a gap, because nothing downstream will doubt it.
  </p>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import type { WorkItem } from '../../types/worknotes';
import WorkItemCrop from './WorkItemCrop.vue';

const props = defineProps<{ item: WorkItem; machineName: string }>();

const stem = computed(() => props.item.target.page ?? '');

/** Somebody other than whoever asked has said something. */
const answered = computed(() =>
    props.item.replies.some((reply) => reply.by !== props.item.author.by),
);
</script>

<style scoped>
.body {
  margin: 0 0 0.5rem;
  white-space: pre-wrap;
  line-height: 1.5;
}

.excerpt {
  margin: 0.25rem 0 0;
  font-size: 0.8125rem;
  font-style: italic;
  color: var(--color-text-muted);
}

.answered,
.prompt {
  display: flex;
  align-items: center;
  gap: 0.375rem;
  margin: 0.5rem 0 0;
  font-size: 0.8125rem;
  line-height: 1.4;
}

.muted {
  color: var(--color-text-muted);
}
</style>
