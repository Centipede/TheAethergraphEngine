<template>
  <form class="new-item" @submit.prevent="submit">
    <div class="row">
      <label>
        About
        <select v-model="scope" class="control">
          <option value="book">The whole book</option>
          <option value="page">One page</option>
        </select>
      </label>

      <label v-if="scope === 'page'">
        Page
        <select v-model="pageStem" class="control">
          <option value="">Choose a page…</option>
          <option v-for="page in pages" :key="page.index" :value="stemOfScan(page.scan)">
            {{ page.name || stemOfScan(page.scan) }}
          </option>
        </select>
      </label>

      <label>
        Kind
        <select v-model="kind" class="control">
          <option v-for="option in kindOptions" :key="option.kind" :value="option.kind">
            {{ option.label }}
          </option>
        </select>
      </label>

      <label>
        Waiting on
        <select v-model="audience" class="control">
          <option value="anyone">Anyone</option>
          <option value="human">Me</option>
          <option value="agent">The AI</option>
        </select>
      </label>
    </div>

    <p class="hint muted">{{ activeKind.hint }}</p>

    <input
        v-model="title"
        class="control"
        type="text"
        placeholder="One short line: what has to be done"
        required
    >

    <textarea
        v-model="body"
        class="control"
        rows="3"
        placeholder="The detail. Worth writing for somebody who has not been in this conversation."
    ></textarea>

    <label v-if="activeKind.idsLabel" class="ids-field">
      {{ activeKind.idsLabel }}
      <input
          v-model="ids"
          class="control"
          type="text"
          placeholder="par_1_3 par_1_4"
      >
    </label>

    <input
        v-if="activeKind.idsLabel"
        v-model="excerpt"
        class="control"
        type="text"
        placeholder="What the text says there — so the item survives the ids being renumbered"
    >

    <p v-if="problem" class="problem">{{ problem }}</p>

    <div class="buttons">
      <sl-button type="submit" variant="primary" :loading="busy" :disabled="busy">
        Add item
      </sl-button>
      <sl-button type="button" @click="emit('cancel')">Cancel</sl-button>
    </div>
  </form>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { Page } from '../../types';
import type { Audience, NewWorkItem, WorkItemKind, WorkScope } from '../../types/worknotes';
import { kindMeta, kindsForScope, stemOfScan } from '../../utils/workItems';

const props = defineProps<{
  pages: Page[];
  /** Pre-selected page stem, when the user came from one. */
  initialPage?: string;
}>();

const emit = defineEmits<{
  create: [item: NewWorkItem];
  cancel: [];
}>();

const busy = ref(false);

const scope = ref<WorkScope>(props.initialPage ? 'page' : 'book');
const pageStem = ref(props.initialPage ?? '');
const kind = ref<WorkItemKind>('note');
const audience = ref<Audience>('anyone');
const title = ref('');
const body = ref('');
const ids = ref('');
const excerpt = ref('');
const problem = ref('');

// Sections are not pickable yet: the structure work that would give them a
// picker is still ahead, and a free-text path_id field would be a trap.
const kindOptions = computed(() => kindsForScope(scope.value));
const activeKind = computed(() => kindMeta(kind.value));

// Moving to the book level has to drop a kind that only exists on a page,
// or the form would offer something the server will refuse.
watch(scope, () => {
  if (!kindOptions.value.some((option) => option.kind === kind.value)) {
    kind.value = kindOptions.value[0]?.kind ?? 'note';
  }
});

/** Ids typed with spaces, commas or both. */
function parseIds(raw: string): string[] {
  return raw
      .split(/[\s,]+/)
      .map((id) => id.trim())
      .filter(Boolean);
}

function submit(): void {
  problem.value = '';

  if (!title.value.trim()) {
    problem.value = 'A title is needed: one short line naming what has to be done.';
    return;
  }
  if (scope.value === 'page' && !pageStem.value) {
    problem.value = 'Choose which page this is about.';
    return;
  }

  const elementIds = parseIds(ids.value);
  if (activeKind.value.requiresIds && elementIds.length === 0) {
    problem.value = `A “${activeKind.value.label}” item has to name the elements it is about.`;
    return;
  }

  busy.value = true;
  emit('create', {
    kind: kind.value,
    target: {
      scope: scope.value,
      page: scope.value === 'page' ? pageStem.value : null,
      section: null,
      element_ids: elementIds,
    },
    title: title.value.trim(),
    body: body.value.trim() || null,
    excerpt: excerpt.value.trim() || null,
    audience: audience.value,
  });
}

/** Called by the page once the server has taken the item. */
function reset(): void {
  busy.value = false;
  title.value = '';
  body.value = '';
  ids.value = '';
  excerpt.value = '';
  problem.value = '';
}

/** Called by the page when the server refused it. */
function failed(message: string): void {
  busy.value = false;
  problem.value = message;
}

defineExpose({ reset, failed });
</script>

<style scoped>
.new-item {
  display: grid;
  gap: 0.5rem;
  padding: 1rem;
  background: var(--color-surface, #fff);
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
}

.row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.75rem;
}

.row label {
  display: grid;
  gap: 0.25rem;
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.02em;
  color: var(--color-text-muted);
}

.ids-field {
  display: grid;
  gap: 0.25rem;
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.02em;
  color: var(--color-text-muted);
}

.control {
  padding: 0.375rem 0.5rem;
  font: inherit;
  font-size: 0.875rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
}

textarea.control {
  resize: vertical;
}

.hint {
  margin: 0;
  font-size: 0.8125rem;
}

.problem {
  margin: 0;
  font-size: 0.875rem;
  color: #b91c1c;
}

.buttons {
  display: flex;
  gap: 0.5rem;
}

.muted {
  color: var(--color-text-muted);
}
</style>
