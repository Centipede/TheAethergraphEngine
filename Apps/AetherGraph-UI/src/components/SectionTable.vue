<template>
  <div class="section-table">
    <div class="section-table-head">
      <span class="col-code">Code</span>
      <span class="col-title">Section</span>
      <span class="col-anchor">Anchor</span>
      <span class="col-path">Coded path</span>
    </div>

    <div v-if="!rows.length" class="section-table-empty">
      This book has no sections yet.
    </div>

    <div
        v-for="row in rows"
        :key="row.path_full"
        class="section-row"
        :class="{
          'is-selected': selected.has(row.path_full),
          'is-current': row.path_full === currentPath,
          'is-flow': row.is_flow,
          'is-default-flow': row.is_default_flow,
          'has-problem': problemsFor.has(row.path_full),
        }"
        :title="rowTooltip(row)"
        @click="$emit('rowClick', row, $event)"
    >
      <!-- The code column is empty for a default flow, and that emptiness is
           the signal: a node with no code is a logical container rather than a
           numbered one. Nothing else in the row says so as plainly. -->
      <span class="col-code">{{ row.section.number_code ?? '' }}</span>

      <span class="col-title" :style="{ paddingLeft: row.depth * 0.9 + 'rem' }">
        <span class="row-kind">{{ row.is_flow ? 'flow' : row.section.kind }}</span>
        <span class="row-name">{{ row.section.title || row.section.path_id }}</span>
        <span v-if="row.is_default_flow" class="row-badge">default</span>
        <span v-if="row.section.is_orphaned" class="row-badge row-badge-warn">orphaned</span>
      </span>

      <!-- The heading this section is anchored to, which is the one fact that
           says whether a headline was filed where the operator meant it. It is
           not editable here -- the anchor comes from the page, not from the
           tree -- so it reads as the plain pair it is. -->
      <span class="col-anchor">{{ anchorOf(row) }}</span>

      <span class="col-path">
        <span class="row-coded">{{ row.path_coded || '—' }}</span>
        <sl-icon
            v-if="problemsFor.has(row.path_full)"
            name="exclamation-triangle-fill"
            class="row-problem"
        ></sl-icon>
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import type { SectionRow, StructureProblem } from '../types';

const props = defineProps<{
  rows: SectionRow[];
  /** Every section in the current selection, by `path_full`. */
  selected: Set<string>;
  /** The one whose properties the editor is showing. */
  currentPath: string | null;
  problemsFor: Map<string, StructureProblem[]>;
}>();

defineEmits<{
  rowClick: [row: SectionRow, event: MouseEvent];
}>();

/**
 * `page · block_id` of the heading this section was made from.
 *
 * An em dash for a node that has none: a flow is a logical container with no
 * heading on any page, and a section somebody made by hand has none either. The
 * blank is therefore information rather than a gap -- nothing in the book
 * anchors that row.
 */
function anchorOf(row: SectionRow): string {
  const headline = row.section.headline;
  if (!headline) return '—';
  return `${headline.page} · ${headline.block_id}`;
}

/**
 * The machine path, and whatever is wrong with the row.
 *
 * `path_full` is in the tooltip rather than in a column of its own because it
 * is the identity, not the reading: the operator cites the coded path and only
 * needs the machine one when something has to be named to an agent.
 */
function rowTooltip(row: SectionRow): string {
  const lines = [row.path_full];
  for (const problem of props.problemsFor.get(row.path_full) ?? []) {
    lines.push(`${problem.kind}: ${problem.message}`);
  }
  return lines.join('\n');
}
</script>

<style scoped>
.section-table {
  font-size: 0.85rem;
  user-select: none;
}

.section-table-head,
.section-row {
  display: grid;
  grid-template-columns: 4.5rem 1fr 9rem 9rem;
  gap: 0.5rem;
  align-items: baseline;
  padding: 0.2rem 0.6rem;
}

.section-table-head {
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

.section-table-empty {
  padding: 1rem 0.6rem;
  color: var(--color-text-muted, #6c757d);
}

.section-row {
  cursor: pointer;
  border-left: 2px solid transparent;
}

.section-row:hover {
  background: var(--color-bg-muted, #f1f3f5);
}

.section-row.is-selected {
  background: var(--sl-color-primary-100);
}

.section-row.is-current {
  border-left-color: var(--sl-color-primary-600);
}

/* A flow is a logical container, so it is set apart from the numbered rows
   rather than indented differently -- its depth is real structure. */
.section-row.is-flow .row-name {
  font-style: italic;
}

.col-code {
  font-variant-numeric: tabular-nums;
  color: var(--color-text-muted, #6c757d);
}

.section-row.is-default-flow .col-code,
.section-row.is-flow .col-code {
  color: var(--color-text-muted, #6c757d);
}

.col-title {
  min-width: 0;
  display: flex;
  align-items: baseline;
  gap: 0.4rem;
  overflow: hidden;
}

.row-kind {
  font-size: 0.65rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--color-text-muted, #6c757d);
  flex-shrink: 0;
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

.row-badge-warn {
  background: var(--sl-color-warning-100);
  color: var(--sl-color-warning-700);
}

/* The anchor is an address, so it is set like one: monospaced digits, quiet,
   and clipped rather than wrapped -- a long block id must not push the coded
   path out of line. */
.col-anchor {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-text-muted, #6c757d);
  font-variant-numeric: tabular-nums;
}

.col-path {
  display: flex;
  align-items: baseline;
  gap: 0.3rem;
  justify-content: space-between;
  color: var(--color-text-muted, #6c757d);
  font-variant-numeric: tabular-nums;
}

.row-problem {
  color: var(--sl-color-warning-600);
  flex-shrink: 0;
}
</style>
