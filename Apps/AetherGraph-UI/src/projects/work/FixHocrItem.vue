<template>
  <p v-if="item.body" class="body">{{ item.body }}</p>
  <p v-else class="muted body">
    No instructions were given, which makes this hard to act on — the excerpt and the
    crop are all there is to go on.
  </p>

  <div class="ids">
    <button
        v-for="id in item.target.element_ids"
        :key="id"
        type="button"
        class="id-chip"
        :class="{ open: shown.has(id) }"
        @click="toggle(id)"
    >
      <sl-icon :name="shown.has(id) ? 'eye-slash' : 'eye'"></sl-icon>
      {{ id }}
    </button>

    <button type="button" class="id-chip all" @click="toggleAll">
      {{ allShown ? 'Hide all' : 'Show all' }}
    </button>
  </div>

  <WorkItemCrop
      v-for="id in visible"
      :key="id"
      :machine-name="machineName"
      :stem="stem"
      :element-id="id"
  />

  <p v-if="item.excerpt" class="excerpt">
    Said at the time: “{{ item.excerpt }}”
  </p>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import type { WorkItem } from '../../types/worknotes';
import WorkItemCrop from './WorkItemCrop.vue';

const props = defineProps<{ item: WorkItem; machineName: string }>();

const stem = computed(() => props.item.target.page ?? '');

const shown = ref(new Set<string>());
const visible = computed(() => props.item.target.element_ids.filter((id) => shown.value.has(id)));
const allShown = computed(
    () => props.item.target.element_ids.length > 0 && visible.value.length === props.item.target.element_ids.length,
);

function toggle(id: string): void {
  const next = new Set(shown.value);
  if (next.has(id)) {
    next.delete(id);
  } else {
    next.add(id);
  }
  shown.value = next;
}

function toggleAll(): void {
  shown.value = allShown.value ? new Set() : new Set(props.item.target.element_ids);
}
</script>

<style scoped>
.body {
  margin: 0;
  white-space: pre-wrap;
  line-height: 1.5;
}

.ids {
  display: flex;
  flex-wrap: wrap;
  gap: 0.375rem;
  margin-top: 0.625rem;
}

.id-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.125rem 0.5rem;
  font: inherit;
  font-family: monospace;
  font-size: 0.75rem;
  color: var(--color-text);
  background: var(--color-bg-muted, #f1f3f5);
  border: 1px solid var(--color-border);
  border-radius: 999px;
  cursor: pointer;
}

.id-chip.open {
  background: var(--color-bg-selected, #e7f1ff);
  color: var(--color-accent);
}

.id-chip.all {
  font-family: inherit;
}

.excerpt {
  margin: 0.5rem 0 0;
  font-size: 0.8125rem;
  font-style: italic;
  color: var(--color-text-muted);
}

.muted {
  color: var(--color-text-muted);
  font-size: 0.875rem;
}
</style>
