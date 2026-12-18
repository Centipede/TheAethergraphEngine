<template>
  <div class="wi-panel">
    <div class="wi-filters">
      <div class="wi-filter-row">
        <button
            v-for="option in STATUSES"
            :key="option.value"
            type="button"
            class="wi-chip wide"
            :class="{ on: filter.status === option.value }"
            :title="option.hint"
            @click="filter = { ...filter, status: option.value }"
        >
          {{ option.label }}
        </button>
      </div>

      <div class="wi-filter-row">
        <span class="wi-filter-label">By</span>
        <button
            v-for="who in WORKERS"
            :key="`by-${who.value}`"
            type="button"
            class="wi-chip"
            :class="{ on: filter.author === who.value }"
            :title="`Written by ${who.long}`"
            @click="toggleAuthor(who.value)"
        >
          <sl-icon :name="who.icon"></sl-icon>
          {{ who.label }}
        </button>
      </div>

      <div class="wi-filter-row">
        <span class="wi-filter-label">For</span>
        <button
            v-for="who in WORKERS"
            :key="`for-${who.value}`"
            type="button"
            class="wi-chip"
            :class="{ on: filter.audience === who.value }"
            :title="`Waiting on ${who.long}`"
            @click="toggleAudience(who.value)"
        >
          <sl-icon :name="who.icon"></sl-icon>
          {{ who.label }}
        </button>

        <button
            type="button"
            class="wi-chip"
            :class="{ on: thisPageOnly }"
            title="Only the page being worked on"
            @click="thisPageOnly = !thisPageOnly"
        >
          <sl-icon name="file-earmark-image"></sl-icon>
          Here
        </button>
      </div>
    </div>

    <p v-if="!queue.length" class="wi-empty">
      <template v-if="narrowed">Nothing matches these filters.</template>
      <template v-else-if="hasOffPageItems">
        Nothing on the pages. The book's own notes are on the
        <RouterLink :to="workPageLink">Work page</RouterLink>.
      </template>
      <template v-else>
        Nothing marked up. Ask the AI to leave items where it needs a hand, or add
        them on the <RouterLink :to="workPageLink">Work page</RouterLink>.
      </template>
    </p>

    <ul v-else class="wi-list">
      <li
          v-for="entry in queue"
          :key="entry.item.id"
          class="wi-item"
          :class="{
            current: entry.pageIndex === currentPageIndex,
            open: expandedId === entry.item.id,
            done: entry.item.status === 'done',
          }"
      >
        <div class="wi-line">
          <button type="button" class="wi-row" :title="rowTooltip(entry.item)" @click="pick(entry)">
            <sl-icon class="wi-kind" :name="kindMeta(entry.item.kind).icon"></sl-icon>
            <code class="wi-id">{{ entry.item.id }}</code>
            <span class="wi-page">{{ pageLabel(entry.pageIndex) }}</span>
            <span class="wi-title">{{ entry.item.title }}</span>
            <sl-icon v-if="entry.item.author.by === 'agent'" class="wi-by" name="robot"></sl-icon>
          </button>

          <RouterLink
              class="wi-open"
              :to="itemLink(entry.item)"
              :title="`Open ${entry.item.id} on the Work page`"
          >
            <sl-icon name="box-arrow-up-right" :label="`Open ${entry.item.id} on the Work page`"></sl-icon>
          </RouterLink>
        </div>

        <div v-if="expandedId === entry.item.id" class="wi-detail">
          <p v-if="entry.item.body" class="wi-body">{{ entry.item.body }}</p>

          <p v-if="entry.item.target.element_ids.length" class="wi-ids">
            <code v-for="id in entry.item.target.element_ids" :key="id">{{ id }}</code>
          </p>

          <p v-if="entry.item.excerpt" class="wi-excerpt">“{{ entry.item.excerpt }}”</p>

          <p v-if="entry.item.replies.length" class="wi-replies">
            {{ entry.item.replies.length }}
            {{ entry.item.replies.length === 1 ? 'reply' : 'replies' }} —
            <RouterLink :to="itemLink(entry.item)">read them</RouterLink>
          </p>

          <div class="wi-actions">
            <button type="button" class="wi-action" :disabled="busyId === entry.item.id" @click="toggleDone(entry.item)">
              <sl-icon :name="entry.item.status === 'open' ? 'check2-square' : 'arrow-counterclockwise'"></sl-icon>
              {{ entry.item.status === 'open' ? 'Done' : 'Reopen' }}
            </button>

            <RouterLink class="wi-action" :to="modeLink(entry)">
              <sl-icon name="box-arrow-up-right"></sl-icon>
              {{ modeLabel(entry.item) }}
            </RouterLink>

            <RouterLink class="wi-action" :to="itemLink(entry.item)">
              <sl-icon name="chat-left-text"></sl-icon>
              Reply
            </RouterLink>
          </div>
        </div>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { RouterLink, type RouteLocationRaw } from 'vue-router';
import type { Page } from '../types';
import type { WorkItem, Worker, WorkStatus } from '../types/worknotes';
import { useWorkNotesContext } from '../composables/useWorkNotes';
import {
  emptyFilter,
  entryAfter,
  folioRouteFor,
  kindMeta,
  matchesFilter,
  pageQueue,
  queuePages,
  stemOfScan,
  stepToPageWithWork,
  type QueueEntry,
  type WorkFilter,
} from '../utils/workItems';

/**
 * The work queue as a navigator, for the left sidebar of a page workspace.
 *
 * Only page items are listed, because this panel's whole job is to take you
 * somewhere: an item at book scope points at no page, and an item whose page
 * the book no longer holds cannot be reached. Both are the Work page's
 * business, and the empty state says so rather than leaving the user to
 * wonder. When section workspaces arrive, the same panel takes a `scope` prop
 * and swaps `pageQueue` for the section equivalent.
 *
 * The items come from the app-level work-notes context, already loaded for the
 * nav bar's count, so opening the panel costs no request. The pages are passed
 * in because the workspace has them -- the panel must not fetch a second copy
 * of a page database the workspace is already holding.
 */
const props = defineProps<{
  machineName: string;
  pages: Page[];
  /** The page being worked, for "Here" and for the prev/next arrows. */
  currentPageIndex: number | null;
}>();

const emit = defineEmits<{
  /** Go to this page, in this workspace. The workspace owns navigation. */
  navigate: [pageIndex: number];
}>();

const { items, setStatus } = useWorkNotesContext();

const STATUSES: { value: WorkStatus | 'all'; label: string; hint: string }[] = [
  { value: 'open', label: 'To do', hint: 'Items still waiting' },
  { value: 'done', label: 'Done', hint: 'Items already settled' },
  { value: 'all', label: 'All', hint: 'Both' },
];

const WORKERS: { value: Worker; label: string; long: string; icon: string }[] = [
  { value: 'human', label: 'me', long: 'me', icon: 'person' },
  { value: 'agent', label: 'AI', long: 'the AI', icon: 'robot' },
];

/**
 * Filter state is this panel's own and does not persist.
 *
 * Which panels are open is a lasting preference; which slice of the queue you
 * were looking at an hour ago is not, and a panel that reopens filtered down
 * to nothing reads as an empty queue.
 */
const filter = ref<WorkFilter>({ ...emptyFilter(), scopes: ['page'] });
const thisPageOnly = ref(false);
const expandedId = ref<string | null>(null);
const busyId = ref<string | null>(null);

/** The three-way chips: clicking the one that is on turns it back to "either". */
function toggleAuthor(who: Worker): void {
  filter.value = { ...filter.value, author: filter.value.author === who ? 'all' : who };
}

function toggleAudience(who: Worker): void {
  filter.value = { ...filter.value, audience: filter.value.audience === who ? 'all' : who };
}

const matching = computed(() => items.value.filter((item) => matchesFilter(item, filter.value)));

/** Everything the filters keep that this panel can navigate to. */
const fullQueue = computed(() => pageQueue(matching.value, props.pages));

const queue = computed(() =>
    thisPageOnly.value
        ? fullQueue.value.filter((entry) => entry.pageIndex === props.currentPageIndex)
        : fullQueue.value,
);

/**
 * Whether the queue is empty because there is nothing, or because what there
 * is lives off the pages -- a distinction worth drawing, since the panel
 * cannot show a book-level note and the user would otherwise read the empty
 * list as "no work".
 */
const hasOffPageItems = computed(() => matching.value.length > 0);

const narrowed = computed(() => {
  const base = emptyFilter();
  return (
      thisPageOnly.value ||
      filter.value.status !== base.status ||
      filter.value.author !== base.author ||
      filter.value.audience !== base.audience
  );
});

/** The arrows step between pages, not items: several items on one page are one stop. */
const stops = computed(() => queuePages(fullQueue.value));

const hasPrev = computed(() => stepToPageWithWork(stops.value, props.currentPageIndex, -1) !== null);
const hasNext = computed(() => stepToPageWithWork(stops.value, props.currentPageIndex, 1) !== null);

function step(delta: 1 | -1): void {
  const target = stepToPageWithWork(stops.value, props.currentPageIndex, delta);
  if (target === null) return;
  emit('navigate', target);

  // Open the first item waiting there, so the arrow answers "what is wrong
  // here" and not only "where".
  const first = fullQueue.value.find((entry) => entry.pageIndex === target);
  expandedId.value = first ? first.item.id : null;
}

const pageByIndex = computed(() => new Map(props.pages.map((page) => [page.index, page])));

function pageLabel(pageIndex: number): string {
  const page = pageByIndex.value.get(pageIndex);
  if (!page) return '?';
  return page.name?.trim() || stemOfScan(page.scan);
}

function rowTooltip(item: WorkItem): string {
  const meta = kindMeta(item.kind);
  const who = item.author.label || (item.author.by === 'agent' ? 'the AI' : 'me');
  return [`${item.id} · ${meta.label} · by ${who}`, item.title, item.body ?? '']
      .filter(Boolean)
      .join('\n');
}

function modeLabel(item: WorkItem): string {
  return item.kind === 'rescan' ? 'Recognise' : 'Edit';
}

function modeLink(entry: QueueEntry): RouteLocationRaw {
  const page = pageByIndex.value.get(entry.pageIndex);
  return {
    name: folioRouteFor(entry.item.kind),
    params: { machineName: props.machineName, page: page ? stemOfScan(page.scan) : '' },
  };
}

/** A row is both a destination and a disclosure: go there, and say what is wrong. */
function pick(entry: QueueEntry): void {
  expandedId.value = expandedId.value === entry.item.id ? null : entry.item.id;
  if (entry.pageIndex !== props.currentPageIndex) {
    emit('navigate', entry.pageIndex);
  }
}

/**
 * Tick an item off, and move on to the next piece of work.
 *
 * Settling an item from the navigator is a step in a walk: the panel opens the
 * next item waiting and takes the workspace to its page, so the user carries on
 * rather than hunting for where they were. The successor is read from the
 * visible queue before the write, so the filters and "Here" decide what counts
 * as next, and it is only acted on once the server has confirmed the tick --
 * nothing is written optimistically, and a failed tick must not move anybody.
 *
 * Reopening moves nothing. It undoes a mistake; it is not progress.
 */
async function toggleDone(item: WorkItem): Promise<void> {
  const closing = item.status === 'open';
  const next = closing ? entryAfter(queue.value, item.id) : null;

  busyId.value = item.id;
  try {
    const saved = await setStatus(item.id, closing ? 'done' : 'open');
    if (!saved || !closing) return;

    // Null at the end of the queue: collapse and stay put. The work is done
    // and there is nowhere further to go.
    expandedId.value = next ? next.item.id : null;
    if (next && next.pageIndex !== props.currentPageIndex) {
      emit('navigate', next.pageIndex);
    }
  } finally {
    busyId.value = null;
  }
}

const workPageLink = computed((): RouteLocationRaw => ({
  name: 'project-work',
  params: { machineName: props.machineName },
}));

/**
 * The Work page, at this item.
 *
 * A RouterLink and not a click handler, because this is the way out of the
 * navigator and into the only place an item can be replied to or edited: it
 * needs a real href, so the page it leads to can be opened in a second tab
 * with the book still open in the first.
 */
function itemLink(item: WorkItem): RouteLocationRaw {
  return {
    name: 'project-work',
    params: { machineName: props.machineName },
    hash: `#${item.id}`,
  };
}

// An item that has been filtered out of the list should not stay expanded
// underneath a row that is no longer there.
watch(queue, (entries) => {
  if (expandedId.value && !entries.some((entry) => entry.item.id === expandedId.value)) {
    expandedId.value = null;
  }
});

defineExpose({
  /** How many items the panel is showing, for the sidebar label. */
  count: computed(() => queue.value.length),
  hasPrev,
  hasNext,
  step,
});
</script>

<style scoped>
.wi-panel {
  display: flex;
  flex-direction: column;
  font-size: 0.75rem;
}

.wi-filters {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.35rem 0.4rem;
  border-bottom: 1px solid var(--color-border, #dee2e6);
}

.wi-filter-row {
  display: flex;
  align-items: center;
  gap: 0.2rem;
}

.wi-filter-label {
  flex: 0 0 1.6rem;
  color: var(--color-text-muted, #6c757d);
  text-transform: uppercase;
  letter-spacing: 0.04em;
  font-size: 0.65rem;
  font-weight: 600;
}

.wi-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.15rem;
  padding: 0.1rem 0.35rem;
  font: inherit;
  font-size: 0.7rem;
  line-height: 1.4;
  color: var(--color-text-muted, #6c757d);
  background: var(--color-bg-muted, #f1f3f5);
  border: 1px solid transparent;
  border-radius: 999px;
  cursor: pointer;
  white-space: nowrap;
}

.wi-chip.wide {
  flex: 1 1 0;
  justify-content: center;
}

.wi-chip.on {
  color: var(--sl-color-primary-700);
  background: var(--sl-color-primary-100);
  border-color: var(--sl-color-primary-400);
}

.wi-empty {
  margin: 0;
  padding: 0.6rem 0.75rem;
  color: var(--color-text-muted, #6c757d);
  line-height: 1.5;
}

.wi-list {
  list-style: none;
  margin: 0;
  padding: 0;
}

.wi-item {
  border-bottom: 1px solid var(--color-border, #dee2e6);
}

.wi-item.current {
  background: var(--color-bg-muted, #f1f3f5);
}

.wi-line {
  display: flex;
  align-items: center;
}

.wi-row {
  display: flex;
  align-items: center;
  gap: 0.3rem;
  /* Shares the line with the link to the Work page, and gives up the width. */
  flex: 1 1 auto;
  min-width: 0;
  padding: 0.25rem 0.4rem;
  font: inherit;
  font-size: 0.75rem;
  text-align: left;
  color: var(--color-text, #212529);
  background: none;
  border: 0;
  border-left: 2px solid transparent;
  cursor: pointer;
}

.wi-item.current .wi-row {
  border-left-color: var(--sl-color-primary-500);
}

.wi-row:hover {
  background: var(--color-bg-muted, #f1f3f5);
}

.wi-item.done .wi-row {
  color: var(--color-text-muted, #6c757d);
  text-decoration: line-through;
}

.wi-open {
  flex: 0 0 auto;
  display: inline-flex;
  padding: 0.25rem 0.4rem;
  font-size: 0.7rem;
  color: var(--color-text-muted, #6c757d);
  text-decoration: none;
}

.wi-open:hover {
  color: var(--sl-color-primary-700);
  background: var(--color-bg-muted, #f1f3f5);
}

.wi-kind {
  flex: 0 0 auto;
  color: var(--color-text-muted, #6c757d);
}

/* Printed as the AI writes it, so a cited id can be matched by eye. */
.wi-id {
  flex: 0 0 auto;
  font-family: var(--mono);
  font-size: 0.65rem;
  color: var(--color-text-muted, #6c757d);
  font-variant-numeric: tabular-nums;
}

.wi-page {
  flex: 0 0 auto;
  max-width: 3.5rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
  color: var(--color-text-muted, #6c757d);
}

.wi-title {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wi-by {
  flex: 0 0 auto;
  color: var(--color-text-muted, #6c757d);
  font-size: 0.7rem;
}

.wi-detail {
  padding: 0.1rem 0.5rem 0.45rem 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

.wi-body {
  margin: 0;
  line-height: 1.45;
  color: var(--color-text, #212529);
}

.wi-ids {
  margin: 0;
  display: flex;
  flex-wrap: wrap;
  gap: 0.2rem;
}

.wi-ids code {
  padding: 0 0.25rem;
  font-size: 0.65rem;
  background: var(--color-bg-muted, #f1f3f5);
  border-radius: 0.2rem;
}

.wi-excerpt,
.wi-replies {
  margin: 0;
  color: var(--color-text-muted, #6c757d);
  line-height: 1.45;
}

.wi-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem;
}

.wi-action {
  display: inline-flex;
  align-items: center;
  gap: 0.2rem;
  padding: 0.1rem 0.35rem;
  font: inherit;
  font-size: 0.7rem;
  color: var(--sl-color-primary-700);
  background: none;
  border: 1px solid var(--color-border, #dee2e6);
  border-radius: 0.25rem;
  text-decoration: none;
  cursor: pointer;
}

.wi-action:hover {
  background: var(--color-bg-muted, #f1f3f5);
}

.wi-action[disabled] {
  opacity: 0.5;
  cursor: default;
}
</style>
