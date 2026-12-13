<template>
  <p v-if="item.body" class="body">{{ item.body }}</p>

  <p class="scope-line">
    <strong v-if="wholePage">The whole page</strong>
    <strong v-else>{{ item.target.element_ids.length }} area(s)</strong>
    wants scanning again.
  </p>

  <div v-if="!wholePage" class="ids">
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
  </div>

  <WorkItemCrop
      v-for="id in visible"
      :key="id"
      :machine-name="machineName"
      :stem="stem"
      :element-id="id"
  />

  <p v-if="item.excerpt" class="excerpt muted">
    Said at the time: “{{ item.excerpt }}”
  </p>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import type { WorkItem } from '../../types/worknotes';
import WorkItemCrop from './WorkItemCrop.vue';

const props = defineProps<{ item: WorkItem; machineName: string }>();

/** No ids means the whole page: the commonest rescan request there is. */
const wholePage = computed(() => props.item.target.element_ids.length === 0);

const stem = computed(() => props.item.target.page ?? '');

const shown = ref(new Set<string>());
const visible = computed(() => props.item.target.element_ids.filter((id) => shown.value.has(id)));

function toggle(id: string): void {
  const next = new Set(shown.value);
  if (next.has(id)) {
    next.delete(id);
  } else {
    next.add(id);
  }
  shown.value = next;
}
</script>

<style scoped>
.body {
  margin: 0 0 0.5rem;
  white-space: pre-wrap;
  line-height: 1.5;
}

.scope-line {
  margin: 0;
  font-size: 0.875rem;
}

.ids {
  display: flex;
  flex-wrap: wrap;
  gap: 0.375rem;
  margin-top: 0.5rem;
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

.excerpt {
  margin: 0.5rem 0 0;
  font-size: 0.8125rem;
  font-style: italic;
}

.muted {
  color: var(--color-text-muted);
}
</style>
