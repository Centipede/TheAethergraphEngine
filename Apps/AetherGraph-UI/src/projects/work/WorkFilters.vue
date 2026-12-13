<template>
  <div class="filters">
    <sl-button-group label="Status">
      <sl-button
          v-for="option in STATUSES"
          :key="option.value"
          size="small"
          :variant="model.status === option.value ? 'primary' : 'default'"
          @click="patch({ status: option.value })"
      >
        {{ option.label }}
      </sl-button>
    </sl-button-group>

    <select
        class="control"
        :value="model.audience"
        aria-label="Waiting on"
        @change="patch({ audience: ($event.target as HTMLSelectElement).value as Audience | 'all' })"
    >
      <option value="all">Anyone's</option>
      <option value="human">Waiting on me</option>
      <option value="agent">Waiting on the AI</option>
      <option value="anyone">Unassigned</option>
    </select>

    <select
        class="control"
        :value="model.author"
        aria-label="Written by"
        @change="patch({ author: ($event.target as HTMLSelectElement).value as Worker | 'all' })"
    >
      <option value="all">Written by anyone</option>
      <option value="human">Written by me</option>
      <option value="agent">Written by the AI</option>
    </select>

    <div class="kinds">
      <button
          v-for="meta in WORK_ITEM_KINDS"
          :key="meta.kind"
          type="button"
          class="kind-chip"
          :class="{ on: model.kinds.includes(meta.kind) }"
          :title="meta.hint"
          @click="toggleKind(meta.kind)"
      >
        <sl-icon :name="meta.icon"></sl-icon>
        {{ meta.label }}
      </button>
    </div>

    <input
        class="control pages"
        type="text"
        :value="model.pageSpec"
        placeholder="Pages, e.g. i-x, 11-14"
        aria-label="Page range"
        @input="patch({ pageSpec: ($event.target as HTMLInputElement).value })"
    >

    <input
        class="control search"
        type="search"
        :value="model.text"
        placeholder="Search titles, notes, ids"
        aria-label="Search"
        @input="patch({ text: ($event.target as HTMLInputElement).value })"
    >

    <sl-button v-if="narrowed" size="small" variant="text" @click="emit('update', emptyFilter())">
      Clear
    </sl-button>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import type { Audience, Worker, WorkItemKind, WorkStatus } from '../../types/worknotes';
import { WORK_ITEM_KINDS, emptyFilter, type WorkFilter } from '../../utils/workItems';

const props = defineProps<{ model: WorkFilter }>();

const emit = defineEmits<{ update: [filter: WorkFilter] }>();

const STATUSES: { value: WorkStatus | 'all'; label: string }[] = [
  { value: 'open', label: 'To do' },
  { value: 'done', label: 'Done' },
  { value: 'all', label: 'All' },
];

function patch(change: Partial<WorkFilter>): void {
  emit('update', { ...props.model, ...change });
}

function toggleKind(kind: WorkItemKind): void {
  const kinds = props.model.kinds.includes(kind)
      ? props.model.kinds.filter((candidate) => candidate !== kind)
      : [...props.model.kinds, kind];
  patch({ kinds });
}

/** Whether anything has been narrowed away from the default view. */
const narrowed = computed(() => {
  const base = emptyFilter();
  return (
      props.model.status !== base.status ||
      props.model.audience !== base.audience ||
      props.model.author !== base.author ||
      props.model.kinds.length > 0 ||
      props.model.scopes.length > 0 ||
      props.model.pageSpec.trim() !== '' ||
      props.model.text.trim() !== ''
  );
});
</script>

<style scoped>
.filters {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
}

.control {
  padding: 0.3125rem 0.5rem;
  font: inherit;
  font-size: 0.8125rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
}

.pages {
  width: 12rem;
}

.search {
  width: 14rem;
}

.kinds {
  display: flex;
  flex-wrap: wrap;
  gap: 0.25rem;
}

.kind-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.25rem 0.5rem;
  font: inherit;
  font-size: 0.75rem;
  color: var(--color-text-muted);
  background: var(--color-bg-muted, #f1f3f5);
  border: 1px solid transparent;
  border-radius: 999px;
  cursor: pointer;
}

.kind-chip.on {
  color: var(--color-accent);
  background: var(--color-bg-selected, #e7f1ff);
  border-color: var(--color-accent);
}
</style>
