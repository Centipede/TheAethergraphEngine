<template>
  <div class="export-spine">
    <div class="spine-head">
      <span class="col-title">Section</span>
      <span class="col-state">Compiled</span>
      <span class="col-pictures">Pictures</span>
      <span class="col-file">File</span>
    </div>

    <div v-if="!rows.length" class="spine-empty">
      This book has no sections to export. Sections are made in
      <em>Codex&nbsp;→&nbsp;Structure</em>, by promoting a headline.
    </div>

    <div
        v-for="row in rows"
        :key="row.path_full"
        class="spine-row"
        :class="{ 'is-empty': !row.mapped, 'is-missing': row.mapped && !row.compiled }"
        :title="row.path_full"
    >
      <span class="col-title" :style="{ paddingLeft: row.depth * 0.9 + 'rem' }">
        <span class="row-name">{{ row.title }}</span>
        <span v-if="row.children.length" class="row-badge">
          {{ row.children.length }} inside
        </span>
      </span>

      <!-- The one question this screen asks of every section. Three answers,
           and they are not degrees of the same thing: a section with no content
           is finished business, one with content and no compilation is work
           outstanding, and a stale one is work that has to be done again. -->
      <span class="col-state">
        <span v-if="!row.mapped" class="state state-none">no content</span>
        <template v-else-if="row.compiled">
          <span class="state state-done">yes</span>
          <span v-if="row.stale" class="state state-stale">stale</span>
        </template>
        <span v-else class="state state-todo">not yet</span>
      </span>

      <span class="col-pictures">{{ row.images || '' }}</span>

      <!-- Where this section lands in a sectioned export. Shown for both
           formats, because it is also the name the report's lists use and the
           anchor an operator searches a single file for. -->
      <span class="col-file">{{ row.path_full }}.md</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import type { SpineRow } from '../types';

/**
 * The book as the Bindery sees it: every section in reading order, and whether
 * there is anything compiled to export.
 *
 * Its own table rather than
 * [`SectionTable`](./SectionTable.vue), which draws the tree for editing it —
 * selection, folding, codes, anchors, problems. None of that applies here. What
 * an export cares about is one column wide: has this section been compiled, and
 * is that compilation still current. Bending the other table into answering
 * that would have meant a third variant of its grid.
 *
 * Read-only, and with no cursor: the Bindery exports the whole book at once, so
 * there is no row to pick. Fixing a row means going back to the Codex.
 */
defineProps<{
  /** Every section of the book, in reading order, orphans already dropped. */
  rows: SpineRow[];
}>();
</script>

<style scoped>
/* The pane around it is `overflow: hidden`, so the scroll lives here, and the
   sticky head only sticks inside the element that scrolls. */
.export-spine {
  height: 100%;
  overflow-y: auto;
  font-size: 0.85rem;
  user-select: none;
}

.spine-head,
.spine-row {
  display: grid;
  grid-template-columns: 1fr 8rem 5rem 12rem;
  gap: 0.5rem;
  align-items: baseline;
  padding: 0.2rem 0.6rem;
}

.spine-head {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--color-surface, #fff);
  border-bottom: 1px solid var(--color-border, #dee2e6);
  font-size: 0.7rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  font-weight: 600;
  color: var(--color-text-muted, #6c757d);
}

.spine-empty {
  padding: 1rem 0.6rem;
  color: var(--color-text-muted, #6c757d);
}

/* A section with content nobody compiled is the one row the operator has to do
   something about, so it is the one row that is marked. */
.spine-row.is-missing {
  background: var(--sl-color-warning-50, #fff8e1);
}

.spine-row.is-empty .row-name {
  color: var(--color-text-muted, #6c757d);
}

.col-title {
  min-width: 0;
  display: flex;
  align-items: baseline;
  gap: 0.4rem;
  overflow: hidden;
}

.row-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-badge {
  font-size: 0.6rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  padding: 0 0.25rem;
  border-radius: 0.2rem;
  background: var(--color-bg-muted, #f1f3f5);
  color: var(--color-text-muted, #6c757d);
  flex-shrink: 0;
}

.col-state {
  display: flex;
  align-items: baseline;
  gap: 0.3rem;
}

.state {
  font-size: 0.65rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  padding: 0 0.3rem;
  border-radius: 0.2rem;
  white-space: nowrap;
}

.state-done {
  background: var(--sl-color-success-100);
  color: var(--sl-color-success-700);
}

.state-todo {
  background: var(--sl-color-warning-100);
  color: var(--sl-color-warning-700);
}

.state-stale {
  background: var(--sl-color-danger-100);
  color: var(--sl-color-danger-700);
}

.state-none {
  background: var(--color-bg-muted, #f1f3f5);
  color: var(--color-text-muted, #6c757d);
}

.col-pictures {
  color: var(--color-text-muted, #6c757d);
  font-variant-numeric: tabular-nums;
}

/* A file name, set like one: clipped rather than wrapped. */
.col-file {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-text-muted, #6c757d);
  font-variant-numeric: tabular-nums;
}
</style>
