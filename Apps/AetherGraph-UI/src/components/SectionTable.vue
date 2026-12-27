<template>
  <div ref="tableRef" class="section-table">
    <div class="section-table-head" :class="{ 'with-content': mappings }">
      <span class="col-path-id">path_id</span>
      <span class="col-title">Section</span>
      <span class="col-anchor">Anchor</span>
      <span class="col-code">Code</span>
      <span class="col-path">Coded path</span>
      <span v-if="mappings" class="col-content">Content</span>
    </div>

    <div v-if="!rows.length" class="section-table-empty">
      This book has no sections yet.
    </div>

    <div
        v-for="row in rows"
        :key="row.path_full"
        class="section-row"
        :class="{
          'with-content': mappings,
          'is-selected': selected.has(row.path_full),
          'is-current': row.path_full === currentPath,
          'is-flow': row.is_flow,
          'is-default-flow': row.is_default_flow,
          'has-problem': problemsFor.has(row.path_full),
        }"
        :title="rowTooltip(row)"
        @click="$emit('rowClick', row, $event)"
    >
      <!-- The key property, so it leads the row: path_id is what a section is
           cited by, to an agent and in the work notes, while a code is read
           off the page. It is clipped rather than wrapped, and wide enough
           that clipping is the exception. -->
      <span class="col-path-id">{{ row.section.path_id }}</span>

      <span class="col-title" :style="{ paddingLeft: row.depth * 0.9 + 'rem' }">
        <!-- The fold. A leaf keeps the spacer so that the kinds stay in one
             column down the table, and the click never reaches the row: the
             twisty folds, it does not select. -->
        <span
            v-if="hasSubsections(row)"
            class="row-twisty"
            :title="collapsed.has(row.path_full) ? 'Unfold' : 'Fold'"
            @click.stop="$emit('toggleFold', row)"
        >{{ collapsed.has(row.path_full) ? '▸' : '▾' }}</span>
        <span v-else class="row-twisty row-twisty-leaf"></span>

        <span class="row-kind">{{ row.is_flow ? 'flow' : row.section.kind }}</span>
        <span class="row-name">{{ row.section.title || row.section.path_id }}</span>
        <!-- A default flow carries no code, and with the code column no longer
             leading the row that blank is too quiet to be the signal. The
             badge says it instead. -->
        <span v-if="row.is_default_flow" class="row-badge">default</span>
        <span v-if="row.section.is_orphaned" class="row-badge row-badge-warn">orphaned</span>
        <!-- What the fold is holding: the subsections directly under it, so
             a folded chapter still says how much is in there. -->
        <span v-if="collapsed.has(row.path_full)" class="row-badge">
          {{ row.section.subsections.length }} inside
        </span>
      </span>

      <!-- The heading this section is anchored to, which is the one fact that
           says whether a headline was filed where the operator meant it. It is
           not editable here -- the anchor comes from the page, not from the
           tree -- so it reads as the plain pair it is. -->
      <span class="col-anchor">{{ anchorOf(row) }}</span>

      <span class="col-code">{{ row.section.number_code ?? '' }}</span>

      <span class="col-path">
        <span class="row-coded">{{ row.path_coded || '—' }}</span>
        <sl-icon
            v-if="problemsFor.has(row.path_full)"
            name="exclamation-triangle-fill"
            class="row-problem"
        ></sl-icon>
      </span>

      <!-- What the section carries, for a screen that was handed the mappings.
           Compile mode's one question of the tree is which rows hold content at
           all, so it gets a column rather than a badge crowding the title. It
           carries the problem icon too, because the columns it replaces are the
           ones that were holding it. -->
      <span v-if="mappings" class="col-content">
        <sl-icon
            v-if="problemsFor.has(row.path_full)"
            name="exclamation-triangle-fill"
            class="row-problem"
        ></sl-icon>
        {{ mappingLabel(row) }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { nextTick, ref, watch } from 'vue';
import { hasSubsections } from '../utils/sectionTree';
import type { MappingSummary, SectionRow, StructureProblem } from '../types';

const props = defineProps<{
  /**
   * The rows to show: the visible ones, with whatever a fold hides already
   * taken out. Folding is the workspace's state, not the table's -- the
   * keyboard and the selection ranges walk the same list.
   */
  rows: SectionRow[];
  /** Every section in the current selection, by `path_full`. Read only: the
   *  workspace owns the picking, the table only draws it. */
  selected: ReadonlySet<string>;
  /** The one whose properties the editor is showing. */
  currentPath: string | null;
  /** The folded parents, by `path_full`, for the twisties. */
  collapsed: ReadonlySet<string>;
  problemsFor: Map<string, StructureProblem[]>;
  /**
   * What each section's mapping holds, by `path_full`, where the screen has
   * read them. Left out by every screen that has not: the badge appears only
   * for a table that was given this.
   */
  mappings?: Map<string, MappingSummary>;
}>();

defineEmits<{
  rowClick: [row: SectionRow, event: MouseEvent];
  toggleFold: [row: SectionRow];
}>();

const tableRef = ref<HTMLElement | null>(null);

/**
 * Keep the current row on screen.
 *
 * Needed because the arrow keys move the cursor without the browser scrolling
 * anything: the table is not a focus ring of its own. `nearest` makes it a
 * no-op for a row that is already showing, so a mouse click never jumps the
 * table about.
 */
watch(() => props.currentPath, async (path) => {
  if (!path) return;
  await nextTick();
  tableRef.value?.querySelector('.section-row.is-current')
      ?.scrollIntoView({ block: 'nearest' });
});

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
/**
 * What this section's mapping holds: logical blocks and the pages they run
 * over.
 *
 * `no content` is the honest reading of a missing mapping here rather than
 * "not compiled": a mapping exists for every section that holds blocks the
 * moment a sweep runs, so what is missing is the content, not the derivation.
 */
function mappingLabel(row: SectionRow): string {
  const mapping = props.mappings?.get(row.path_full);
  if (!mapping) return 'no content';
  const pages = mapping.pages;
  const where = pages.length > 1
      ? `pp. ${pages[0]}–${pages[pages.length - 1]}`
      : pages.length === 1 ? `p. ${pages[0]}` : 'no pages';
  return `${mapping.content_blocks} blocks · ${where}`;
}

function rowTooltip(row: SectionRow): string {
  const lines = [row.path_full];
  for (const problem of props.problemsFor.get(row.path_full) ?? []) {
    lines.push(`${problem.kind}: ${problem.message}`);
  }
  return lines.join('\n');
}
</script>

<style scoped>
/* The pane around it is `overflow: hidden`, so the scroll lives here. It has
   to: the head is sticky, and a sticky head only sticks inside the element
   that scrolls. */
.section-table {
  height: 100%;
  overflow-y: auto;
  font-size: 0.85rem;
  user-select: none;
}

.section-table-head,
.section-row {
  display: grid;
  grid-template-columns: 6rem 1fr 9rem 3.5rem 9rem;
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

/* The content column, for Compile mode. A variant rather than a sixth column
   everywhere, because every other screen would be giving up a tenth of the row
   to a figure it has not read.
   It takes the place of the code and the coded path: those are what a section
   is cited by, which is Structure mode's business, while this screen is asking
   which rows hold something to read. Both are a click away in Structure, and
   the row's tooltip still carries path_full. */
.section-table-head.with-content,
.section-row.with-content {
  grid-template-columns: 5rem 1fr 8rem 9rem;
}

.section-table-head.with-content .col-code,
.section-table-head.with-content .col-path,
.section-row.with-content .col-code,
.section-row.with-content .col-path {
  display: none;
}

.col-content {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-text-muted, #6c757d);
  font-variant-numeric: tabular-nums;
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

/* An identity, set like one: never wrapped, and never shortened to the point
   of being unusable -- a clipped path_id can at least be read in the editor,
   a wrapped one derails the whole row. */
.col-path-id {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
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

/* The twisty sits at the row's indent, ahead of the kind. Sized so that the
   leaf spacer and the arrow take exactly the same room. */
.row-twisty {
  flex-shrink: 0;
  width: 0.8rem;
  text-align: center;
  font-size: 0.7rem;
  color: var(--color-text-muted, #6c757d);
  cursor: pointer;
}

.row-twisty:hover {
  color: var(--color-text, #212529);
}

.row-twisty-leaf {
  cursor: inherit;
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
