<template>
  <div class="work-page">
    <header class="page-header">
      <div class="header-main">
        <h2>Notes and tasks</h2>
        <p class="summary muted">
          <template v-if="items.length">
            {{ openTotal }} to do<template v-if="forMe > 0">, {{ forMe }} waiting on you</template><template v-if="forAgent > 0">, {{ forAgent }} left for the AI</template>.
            {{ items.length - openTotal }} done.
          </template>
          <template v-else-if="loading">Loading…</template>
          <template v-else>
            Nothing here yet. Leave a note for yourself, or ask the AI to mark up what it
            finds while it works through the book.
          </template>
        </p>
      </div>

      <div class="header-tools">
        <sl-button size="small" :loading="loading" @click="reload">
          <sl-icon slot="prefix" name="arrow-clockwise"></sl-icon>
          Refresh
        </sl-button>
        <sl-button size="small" variant="primary" @click="composing = !composing">
          <sl-icon slot="prefix" name="plus-lg"></sl-icon>
          New item
        </sl-button>
      </div>
    </header>

    <p v-if="error" class="error-message">{{ error }}</p>

    <NewWorkItemForm
        v-if="composing"
        ref="formRef"
        :pages="pages"
        @create="onCreate"
        @cancel="composing = false"
    />

    <WorkFilters :model="filter" @update="filter = $event" />

    <p v-if="pageSpecErrors.length" class="spec-warning">
      {{ pageSpecErrors.join('. ') }}.
    </p>

    <template v-if="visible.length">
      <section v-for="group in groups" :key="group.key" class="group">
        <h3 class="group-head">
          <sl-icon :name="group.icon"></sl-icon>
          {{ group.label }}
          <span class="group-count muted">{{ group.items.length }}</span>
        </h3>

        <div class="group-items">
          <WorkItemCard
              v-for="item in group.items"
              :key="item.id"
              :item="item"
              :class="{ targeted: item.id === targetedId }"
              :machine-name="machineName"
          />
        </div>
      </section>
    </template>

    <p v-else-if="items.length" class="muted empty">
      No items match these filters.
    </p>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { useHead } from '@unhead/vue';
import { useRoute } from 'vue-router';
import type { NewWorkItem, WorkItem } from '../types/worknotes';
import { useWorkNotesContext } from '../composables/useWorkNotes';
import { provideWorkPreviewContext } from '../composables/useWorkPreviews';
import {
  applyFilter,
  emptyFilter,
  openCountFor,
  sortForDisplay,
  stemOfScan,
  type WorkFilter as Filter,
} from '../utils/workItems';
import { buildPageOrder, parsePageRanges } from '../utils/pageRanges';
import NewWorkItemForm from './work/NewWorkItemForm.vue';
import WorkFilters from './work/WorkFilters.vue';
import WorkItemCard from './work/WorkItemCard.vue';

const props = defineProps<{ machineName: string; projectName: string }>();

useHead({ title: computed(() => `Work — ${props.projectName}`) });

const { items, loading, error, refresh, create } = useWorkNotesContext();

// The page database and the hOCR the tiles' crops need, fetched once here and
// shared by every tile on the page.
const machineName = computed(() => props.machineName);
const { pages, reloadPages } = provideWorkPreviewContext(machineName);

const filter = ref<Filter>(emptyFilter());
const composing = ref(false);
const formRef = ref<InstanceType<typeof NewWorkItemForm> | null>(null);

onMounted(() => {
  void reloadPages();
  // The nav bar's count comes from the same context and may be minutes old by
  // the time somebody opens this page.
  void refresh();
});

watch(machineName, () => void reloadPages());

const openTotal = computed(() => items.value.filter((item) => item.status === 'open').length);
const forMe = computed(() => openCountFor(items.value, 'human'));
const forAgent = computed(() => openCountFor(items.value, 'agent'));

const visible = computed(() =>
    sortForDisplay(applyFilter(items.value, filter.value, pages.value), pages.value),
);

/** A page range naming nothing is worth saying out loud, not silently empty. */
const pageSpecErrors = computed(() => {
  const spec = filter.value.pageSpec.trim();
  if (!spec) return [];
  return parsePageRanges(spec, buildPageOrder(pages.value)).errors;
});

interface Group {
  key: string;
  label: string;
  icon: string;
  items: WorkItem[];
}

/**
 * One heading per place: the book, then each page, then each section.
 *
 * Grouping rather than one flat list because the queue is worked page by page
 * -- several items on one page are one trip into the editor.
 */
const groups = computed((): Group[] => {
  const out: Group[] = [];
  let current: Group | null = null;

  for (const item of visible.value) {
    const key = `${item.target.scope}:${item.target.page ?? item.target.section ?? ''}`;
    if (!current || current.key !== key) {
      current = { key, label: labelFor(item), icon: iconFor(item), items: [] };
      out.push(current);
    }
    current.items.push(item);
  }

  return out;
});

function labelFor(item: WorkItem): string {
  if (item.target.scope === 'book') return 'The whole book';
  if (item.target.scope === 'section') return `Section ${item.target.section}`;

  const stem = item.target.page ?? '';
  const page = pages.value.find((candidate) => stemOfScan(candidate.scan) === stem);
  if (!page) return `${stem} — no longer in the book`;
  return page.name ? `Page ${page.name}` : stem;
}

function iconFor(item: WorkItem): string {
  if (item.target.scope === 'book') return 'book';
  if (item.target.scope === 'section') return 'list-nested';
  return 'file-earmark-image';
}

/**
 * Arriving at #wi-22, from the navigator or from an id the AI wrote in prose.
 *
 * The filter is widened rather than obeyed, for the same reason a newly filed
 * item widens it: the item that was asked for beats the filter left behind
 * from last time. The card is then scrolled to and flashed, because landing on
 * twenty cards with no mark on any of them answers nothing.
 *
 * The wanted id is held until it has been shown, because the items arrive from
 * the shared context and may not be loaded yet when the page opens.
 */
const route = useRoute();
const targetedId = ref<string | null>(null);
const wantedId = ref<string | null>(null);
let flashTimer: ReturnType<typeof setTimeout> | undefined;

async function reveal(): Promise<void> {
  const id = wantedId.value;
  if (!id) return;

  const item = items.value.find((candidate) => candidate.id === id);
  // Not loaded yet, or gone for good. The watcher on items tries again.
  if (!item) return;

  if (!applyFilter([item], filter.value, pages.value).length) {
    filter.value = { ...emptyFilter(), status: 'all' };
  }

  await nextTick();
  const card = document.getElementById(id);
  if (!card) return;

  wantedId.value = null;
  const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  card.scrollIntoView({ block: 'center', behavior: still ? 'auto' : 'smooth' });

  targetedId.value = id;
  clearTimeout(flashTimer);
  flashTimer = setTimeout(() => { targetedId.value = null; }, 2600);
}

watch(
    () => route.hash,
    (hash) => {
      wantedId.value = hash.replace(/^#/, '') || null;
      void reveal();
    },
    { immediate: true },
);

watch(items, () => { if (wantedId.value) void reveal(); });

onUnmounted(() => clearTimeout(flashTimer));

async function onCreate(item: NewWorkItem): Promise<void> {
  const created = await create(item);
  if (created) {
    formRef.value?.reset();
    composing.value = false;
    // A new item is the one the user wants to see, whatever the filter says.
    if (!applyFilter([created], filter.value, pages.value).length) {
      filter.value = { ...emptyFilter(), status: 'all' };
    }
  } else {
    formRef.value?.failed(error.value ?? 'The item could not be saved.');
  }
}

async function reload(): Promise<void> {
  await Promise.all([refresh(), reloadPages()]);
}
</script>

<style scoped>
.work-page {
  flex: 1 1 auto;
  min-height: 0;
  width: 100%;
  max-width: 64rem;
  box-sizing: border-box;
  margin: 0 auto;
  padding: 2rem 1rem;
  overflow-y: auto;
  display: grid;
  gap: 1rem;
  align-content: start;
}

.page-header {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
}

.page-header h2 {
  margin: 0;
}

.summary {
  margin: 0.25rem 0 0;
  font-size: 0.875rem;
  max-width: 44rem;
  line-height: 1.5;
}

.header-tools {
  display: flex;
  gap: 0.5rem;
}

.group {
  display: grid;
  gap: 0.5rem;
}

.group-head {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin: 0.5rem 0 0;
  padding-bottom: 0.375rem;
  border-bottom: 1px solid var(--color-border);
  font-size: 0.875rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  color: var(--color-text-muted);
}

.group-count {
  font-size: 0.75rem;
}

.group-items {
  display: grid;
  gap: 0.5rem;
}

/* Scoped styles reach the child card's root element, which is where this lands. */
.targeted {
  animation: flash 2.6s ease-out;
  border-radius: 0.5rem;
}

@keyframes flash {
  0%,
  55% {
    box-shadow: 0 0 0 3px var(--color-accent);
  }

  100% {
    box-shadow: 0 0 0 3px transparent;
  }
}

.empty {
  margin: 1rem 0;
}

.error-message {
  margin: 0;
  color: #dc2626;
}

.spec-warning {
  margin: 0;
  font-size: 0.8125rem;
  color: #b45309;
}

.muted {
  color: var(--color-text-muted);
}
</style>
