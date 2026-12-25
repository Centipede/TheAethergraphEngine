<template>
  <div class="structure-outline">
    <div class="outline-group">
      <div
          v-for="section in flatSections"
          :key="section.path_id"
          class="outline-item section-item"
          :class="{ 'is-linked': section.is_linked }"
          :style="{ paddingLeft: (section.depth * 0.75 + 0.5) + 'rem' }"
      >
        <span class="kind-label">{{ section.kind }}</span>
        <span class="title">{{ section.title }}</span>
      </div>
    </div>

    <template v-if="structure.headlines.length > 0">
      <div class="list-caption">
        <span>Headings</span>
        <span class="list-caption-info" v-if="isFiltered">
          {{ visibleCount }} of {{ structure.headlines.length }}
        </span>
      </div>

      <div class="headline-controls">
        <sl-radio-group
            size="small"
            :value="grouping"
            @sl-change="grouping = ($event.target as HTMLInputElement).value as Grouping"
        >
          <sl-radio-button
              v-for="option in GROUPINGS"
              :key="option.value"
              :value="option.value"
              :title="option.hint"
          >{{ option.label }}
          </sl-radio-button>
        </sl-radio-group>

        <sl-input
            size="small"
            clearable
            placeholder="1-9, 88"
            title="Pages to show: a comma-separated list of page names and ranges"
            :class="{ 'range-invalid': rangeError !== '' }"
            :value="rangeSpec"
            @sl-change="applyRange(($event.target as HTMLInputElement).value)"
            @sl-clear="applyRange('')"
        ></sl-input>
      </div>

      <div class="range-error" v-if="rangeError">{{ rangeError }}</div>

      <div class="kind-filter">
        <button
            type="button"
            class="kind-chip"
            :class="{ 'kind-chip-active': kinds === null }"
            title="Every level"
            @click="clearKinds()"
        >&mdash;
        </button>
        <button
            v-for="option in SECTION_KINDS"
            :key="option.kind"
            type="button"
            class="kind-chip"
            :class="{ 'kind-chip-active': isKindOn(option.kind) }"
            :title="option.kind"
            @click="toggleKind(option.kind)"
        >{{ option.label }}
        </button>
        <button
            v-if="hasUnknownKinds"
            type="button"
            class="kind-chip"
            :class="{ 'kind-chip-active': isKindOn(UNKNOWN_KIND) }"
            title="Level not recorded yet — inject headlines in Assist mode to fill these in"
            @click="toggleKind(UNKNOWN_KIND)"
        >?
        </button>
      </div>

      <div class="outline-group" v-for="group in headlineGroups" :key="group.key">
        <div class="group-label" v-if="group.label">{{ group.label }}</div>
        <div
            v-for="row in group.rows"
            :key="row.key"
            class="outline-item headline-item"
            :class="{
              'is-linked': row.is_linked,
              'is-unplaced': row.pageIndex === null,
              'is-selectable': selectable,
              'is-selected': selected.has(row.id),
            }"
            :title="rowTooltip(row)"
            @click="onRowClick(row, $event)"
        >
          <span class="page-label" v-if="group.showPage">{{ row.page }}</span>
          <span class="kind-label">{{ sectionKindLabel(row.kind) }}</span>
          <span class="block-id">{{ row.block_id }}</span>
        </div>
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type {
  Headline, HeadlineSelection, Page, Section, SectionKind, StructureDb,
} from '../types';
import { buildPageOrder, describeSpan, parsePageRanges } from '../utils/pageRanges';
import {
  SECTION_KINDS,
  UNKNOWN_KIND,
  admitsKind,
  sectionKindLabel,
  type KindFilterKey,
} from '../utils/sectionKinds';

const props = defineProps<{
  structure: StructureDb;
  pages: Page[];
  /**
   * Pick headlines out instead of following them.
   *
   * Off by default, so a page workspace keeps the behaviour it has always had:
   * a row is a way onto its page. The Codex turns it on, because there is
   * nothing on that screen to navigate *to* — a heading there is a candidate
   * for becoming a section, and picking a run of them is the gesture the whole
   * promotion tool is built around.
   */
  selectable?: boolean;
}>();

const emit = defineEmits<{
  /**
   * Go to this page, and to the block the row points at.
   *
   * Named as `WorkItemsPanel`'s event is, and for the same reason: a sidebar
   * panel says where the user wants to be, the workspace owns getting there.
   * The block id rides along for whoever can act on one -- in a folio mode the
   * row is a way into that heading, not only onto its page.
   */
  navigate: [pageIndex: number, blockId: string];
  /**
   * Which headlines are picked, in book order.
   *
   * Book order rather than click order, because the selection is going to
   * become a run of sections and the book's own order is the one that makes
   * sense of them. The panel owns the picking; what to do with it is the
   * workspace's business.
   */
  selectionChange: [selection: HeadlineSelection[]];
}>();

// ── Sections ─────────────────────────────────────────────────────────

interface FlatSection extends Section {
  depth: number;
}

function flatten(sections: Section[], depth = 0): FlatSection[] {
  let result: FlatSection[] = [];
  for (const s of sections) {
    result.push({ ...s, depth });
    if (s.subsections && s.subsections.length > 0) {
      result = result.concat(flatten(s.subsections, depth + 1));
    }
  }
  return result;
}

const flatSections = computed(() => flatten(props.structure.sections));

// ── Headlines ────────────────────────────────────────────────────────
//
// The stored `headlines` array is in *first-touch* order, not book order:
// `structure_sync.rs` splices a page's rows back where that page's first row
// already sat, so a page OCR'd late stays at the end of the array however
// early it falls in the book. Document order within a page is meaningful and
// is preserved; the order across pages is not, so this list always sorts by
// book position instead of trusting the array.

type Grouping = 'none' | '1' | '10' | '100';

const GROUPINGS: { value: Grouping; label: string; hint: string }[] = [
  { value: 'none', label: '—', hint: 'One flat list' },
  { value: '1', label: '1', hint: 'Group by page' },
  { value: '10', label: '10', hint: 'Group in tens of pages' },
  { value: '100', label: '100', hint: 'Group in hundreds of pages' },
];

/** Sorts after every known page, for a headline whose page is gone. */
const UNPLACED = Number.MAX_SAFE_INTEGER;

interface HeadlineRow {
  key: string;
  /** `page/block_id`: the pair a headline is stored under, and picked by. */
  id: string;
  page: string;
  /** Book position of the page, or null when no page carries that name. */
  pageIndex: number | null;
  block_id: string;
  is_linked: boolean;
  kind: SectionKind | null;
}

interface HeadlineGroup {
  key: string;
  /** Null for the single group shown when grouping is off. */
  label: string | null;
  /** False when the group is one page, whose name is already in the label. */
  showPage: boolean;
  rows: HeadlineRow[];
}

interface PlacedHeadline {
  headline: Headline;
  /** Position in the stored array; the tiebreak that keeps document order. */
  origin: number;
  /** Book position of the headline's page, or UNPLACED. */
  order: number;
}

const grouping = ref<Grouping>('10');
/**
 * The levels to show, or null for all of them.
 *
 * Null rather than a full set, so the resting state is "no filter" and the
 * `visibleCount` line stays quiet until the user actually narrows something.
 * Multi-select because a book is not always read top-down: "the H2s only" is as
 * reasonable a question as "down to H2".
 */
const kinds = ref<Set<KindFilterKey> | null>(null);
const rangeSpec = ref('');
const rangeError = ref('');
/** Book positions the range spec admits, or null when no filter is set. */
const rangeIndices = ref<Set<number> | null>(null);

const pageOrder = computed(() => buildPageOrder(props.pages));

const placed = computed<PlacedHeadline[]>(() =>
    props.structure.headlines.map((headline, origin) => ({
      headline,
      origin,
      order: pageOrder.value.indexOf(headline.page) ?? UNPLACED,
    })),
);

const ordered = computed(() =>
    [...placed.value].sort((a, b) => a.order - b.order || a.origin - b.origin),
);

/** Narrowed by the page range, before the level filter is applied. */
const inRange = computed(() => {
  const admitted = rangeIndices.value;
  if (!admitted) return ordered.value;
  return ordered.value.filter((entry) => admitted.has(entry.order));
});

const visible = computed(() =>
    inRange.value.filter((entry) => admitsKind(kinds.value, entry.headline.kind ?? null)),
);

const isFiltered = computed(() => rangeIndices.value !== null || kinds.value !== null);
const visibleCount = computed(() => visible.value.length);

/**
 * Whether any row in range has no level recorded.
 *
 * Drives the `?` chip, which is therefore absent from a project that has been
 * reconciled -- and present, as the only way to reach those rows, in one that
 * has not. Measured on `inRange` rather than on `visible`, or deselecting `?`
 * would remove the chip that undoes it.
 */
const hasUnknownKinds = computed(() =>
    inRange.value.some((entry) => (entry.headline.kind ?? null) === null),
);

function isKindOn(key: KindFilterKey): boolean {
  return kinds.value === null || kinds.value.has(key);
}

function clearKinds(): void {
  kinds.value = null;
}

/**
 * Focus one level, then add or drop others.
 *
 * The first click from the resting state selects *only* that level rather than
 * switching it off. "Show me the parts" is the question this control exists to
 * answer, and the other reading would make it six clicks instead of one, while
 * answering a question nobody asks ("everything except the parts").
 *
 * After that it is an ordinary multi-select, so Part plus H1 is two clicks.
 * Turning the last level off returns to showing everything rather than leaving
 * an empty list with no visible way out of it, which would read as a bug.
 */
function toggleKind(key: KindFilterKey): void {
  if (kinds.value === null) {
    kinds.value = new Set([key]);
    return;
  }
  const next = new Set<KindFilterKey>(kinds.value);
  if (next.has(key)) {
    next.delete(key);
  } else {
    next.add(key);
  }
  kinds.value = next.size === 0 ? null : next;
}

/**
 * Parse the typed spec once, on commit rather than per keystroke. A spec that
 * names nothing leaves the list alone and marks the field, so a typo never
 * looks like a book with no headlines.
 */
function applyRange(raw: string): void {
  rangeSpec.value = raw;
  const spec = raw.trim();
  if (!spec) {
    rangeIndices.value = null;
    rangeError.value = '';
    return;
  }
  const { indices, errors } = parsePageRanges(spec, pageOrder.value);
  if (errors.length > 0) {
    rangeIndices.value = null;
    rangeError.value = errors.join('; ');
    return;
  }
  rangeError.value = '';
  rangeIndices.value = new Set(indices);
}

// The pages usually arrive alongside the structure, but not necessarily
// before it -- re-resolve the spec whenever the page database changes.
watch(() => props.pages, () => {
  if (rangeSpec.value.trim()) applyRange(rangeSpec.value);
});

// ── Picking headlines ────────────────────────────────────────────────
//
// TODO: move this onto `utils/rowSelection.ts`, which the section table now
// uses. The gestures are the same three, so what the swap has to preserve is
// this panel's own two habits: a plain click on the one picked row clears it
// (`clearWhenOnly`), and a run is measured over the rows the level chips leave
// showing, never the whole list. The helper takes both. What would change for
// the operator is shift after a cmd-click, which there keeps the scatter and
// adds the run rather than replacing everything -- the Finder behaviour the
// table was moved to, and the reason to do this at all.
//
// A headline is identified by the pair it is stored under, page and block id.
// Not by its position in the array: the array is in first-touch order and a
// reconcile splices pages back into it, so an index would point somewhere else
// after any edit — and every edit here is followed by a reload.

const selected = ref<Set<string>>(new Set());
/** Where a shift-click measures from. */
const anchorId = ref<string | null>(null);

const headlineId = (headline: { page: string; block_id: string }) =>
    `${headline.page}/${headline.block_id}`;

function emitSelection(): void {
  // In book order, from the full list rather than the visible one: narrowing
  // the filter after picking should not silently shorten what the tool is
  // about to act on.
  emit(
      'selectionChange',
      ordered.value
          .filter((entry) => selected.value.has(headlineId(entry.headline)))
          .map((entry) => ({
            page: entry.headline.page,
            block_id: entry.headline.block_id,
            kind: entry.headline.kind ?? null,
          })),
  );
}

function setSelection(ids: string[]): void {
  selected.value = new Set(ids);
  emitSelection();
}

/**
 * Plain click picks one, cmd/ctrl adds or drops one, shift takes the run from
 * the anchor.
 *
 * The run is measured over the rows *currently visible*, which is the whole
 * point of having the filters: narrow to the H1s, click the first, shift-click
 * the last, and you have every chapter in the book without the sections
 * between them.
 */
function onRowClick(row: HeadlineRow, event: MouseEvent): void {
  if (!props.selectable) {
    goTo(row);
    return;
  }

  if (event.shiftKey && anchorId.value) {
    const order = visible.value.map((entry) => headlineId(entry.headline));
    const from = order.indexOf(anchorId.value);
    const to = order.indexOf(row.id);
    if (from >= 0 && to >= 0) {
      const lo = Math.min(from, to);
      const hi = Math.max(from, to);
      setSelection(order.slice(lo, hi + 1));
      return;
    }
  }

  if (event.metaKey || event.ctrlKey) {
    const next = new Set(selected.value);
    if (next.has(row.id)) next.delete(row.id);
    else next.add(row.id);
    anchorId.value = row.id;
    setSelection([...next]);
    return;
  }

  anchorId.value = row.id;
  // Clicking the one already picked on its own clears it, so there is a way
  // back to no selection without reaching for a button.
  const only = selected.value.size === 1 && selected.value.has(row.id);
  setSelection(only ? [] : [row.id]);
}

/**
 * Drop whatever is no longer there.
 *
 * Every edit reloads the tree, and a headline can go when its page is rescanned
 * or its block stops being a heading. Measured against the whole list, never
 * the filtered one: changing the filter must not quietly shrink a selection.
 */
watch(() => props.structure.headlines, () => {
  if (!selected.value.size) return;
  const live = new Set(props.structure.headlines.map(headlineId));
  const kept = [...selected.value].filter((id) => live.has(id));
  if (kept.length !== selected.value.size) setSelection(kept);
});

/** Clear the picking, for a workspace that has just acted on it. */
function clearSelection(): void {
  anchorId.value = null;
  setSelection([]);
}

defineExpose({ clearSelection });

function toRow(entry: PlacedHeadline): HeadlineRow {
  return {
    key: `${entry.origin}:${entry.headline.page}/${entry.headline.block_id}`,
    id: headlineId(entry.headline),
    page: entry.headline.page,
    // `buildPageOrder` keys on `Page.index`, the authority on book position,
    // so the sort key is also the page the workspace has to go to.
    pageIndex: entry.order === UNPLACED ? null : entry.order,
    block_id: entry.headline.block_id,
    is_linked: entry.headline.is_linked,
    kind: entry.headline.kind ?? null,
  };
}

/**
 * Follow a row to its heading.
 *
 * A row whose page is not in the database goes nowhere -- there is nothing to
 * navigate to, and the tooltip says so rather than the click failing silently.
 */
function goTo(row: HeadlineRow): void {
  if (row.pageIndex === null) return;
  emit('navigate', row.pageIndex, row.block_id);
}

function rowTooltip(row: HeadlineRow): string {
  if (row.pageIndex === null) {
    return `No page named ${row.page} in this project`;
  }
  return `Go to ${row.page} \u00b7 ${row.block_id}`;
}

const headlineGroups = computed<HeadlineGroup[]>(() => {
  const mode = grouping.value;
  if (mode === 'none') {
    return [{ key: 'all', label: null, showPage: true, rows: visible.value.map(toRow) }];
  }

  // Buckets are cut on book position, because page names are not arithmetic.
  // Their labels come back from the names of the pages actually in them, so a
  // bucket reads `10 - 19` in a numbered body and `vii - xvi` in front matter.
  const size = Number(mode);
  const buckets: { key: string; entries: PlacedHeadline[] }[] = [];

  for (const entry of visible.value) {
    const key = entry.order === UNPLACED
        ? `unplaced:${entry.headline.page}`
        : `bucket:${Math.floor(entry.order / size)}`;
    const last = buckets[buckets.length - 1];
    if (last && last.key === key) {
      last.entries.push(entry);
    } else {
      buckets.push({ key, entries: [entry] });
    }
  }

  return buckets.map(({ key, entries }) => ({
    key,
    // The entries are in book order, so the ends of the bucket are its ends.
    label: describeSpan(entries[0].headline.page, entries[entries.length - 1].headline.page),
    showPage: size > 1,
    rows: entries.map(toRow),
  }));
});
</script>

<style scoped>
.structure-outline {
  display: flex;
  flex-direction: column;
}

.outline-group {
  padding: 0.25rem 0;
}

.outline-item {
  padding: 0.2rem 0.5rem;
  font-size: 0.85rem;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  cursor: default;
}

.headline-item.is-selectable {
  cursor: pointer;
}

.headline-item.is-selected {
  background: var(--sl-color-primary-100);
  box-shadow: inset 2px 0 0 var(--sl-color-primary-600);
}

.outline-item:hover {
  background-color: var(--color-bg-muted, #f1f3f5);
}

/*
 * Anchored to a section of the tree.
 *
 * Marked on the level column, in weight and colour, rather than by italicising
 * the row: at this size italics against a muted grey is a difference nobody
 * sees, and whether a heading has been filed yet is the one thing a reader
 * scans this list for. The level chip is where the eye already goes, so that is
 * where the signal belongs -- and the row's own text stays legible, which an
 * italic muted row was not.
 */
.is-linked .kind-label {
  font-weight: 800;
  color: var(--sl-color-primary-700);
}

.kind-label {
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  margin-right: 0.5rem;
  color: var(--color-text-muted, #6c757d);
}

.page-label {
  font-weight: 600;
  margin-right: 0.5rem;
}

.block-id {
  color: var(--color-text-muted, #6c757d);
  font-size: 0.8rem;
}

/*
 * Indented past the section tree's rows: these hang under a caption and the
 * controls, and the step in says they belong to that list rather than to the
 * tree above it.
 */
.headline-item {
  padding-left: 0.9rem;
  cursor: pointer;
}

/* Narrower than the section tree's, which has a whole row to itself. */
.headline-item .kind-label {
  margin-right: 0.35rem;
}

/* Nowhere to go: no page in the database carries this row's name. */
.headline-item.is-unplaced {
  cursor: default;
  opacity: 0.6;
}

/*
 * Deliberately not a `.sidebar-lead`: that global class belongs to the pane
 * headers in PageWorkspace, which fold their panel when clicked. Worn here it
 * made this caption look exactly like the control above it while doing
 * nothing, and with the sidebar folded it became a second rotated rail label.
 * This is only a caption, so it is styled as one -- same quiet treatment as
 * `.group-label` below, plus a rule to part it from the section tree above.
 */
.list-caption {
  display: flex;
  flex-direction: row;
  align-items: baseline;
  gap: 0.35rem;
  padding: 0.45rem 0.5rem 0.15rem;
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--color-text-dimmed, #6c757d);
  cursor: default;
}

.list-caption-info {
  font-weight: 300;
  text-transform: none;
  letter-spacing: 0;
}

/*
 * The sidebar is 14rem wide, so the grouping buttons and the range field do
 * not fit on one line -- side by side the field shrinks to nothing. Stacked.
 */
.headline-controls {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 0.25rem;
  padding: 0.3rem 0.5rem;
}

.headline-controls sl-radio-group::part(form-control-input) {
  display: flex;
}

.headline-controls sl-radio-button {
  flex: 1 1 0;
}

.headline-controls sl-radio-button::part(button) {
  padding: 0 0.35rem;
  font-size: 0.7rem;
  min-height: 1.4rem;
  line-height: 1.4rem;
}

.headline-controls sl-input {
  min-width: 0;
}

.headline-controls sl-input::part(input) {
  padding-inline: 0.25rem;
  font-size: 0.75rem;
}

.headline-controls sl-input.range-invalid::part(base) {
  border-color: var(--sl-color-danger-500, #ef4444);
}

.range-error {
  padding: 0 0.5rem 0.25rem;
  font-size: 0.7rem;
  color: var(--sl-color-danger-600, #dc2626);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/*
 * The level chips. Seven labels plus the reset will not sit on one line in a
 * 14rem sidebar, so they wrap -- which is also why these are plain buttons
 * rather than an sl-radio-group: a radio group is single-select and does not
 * wrap, and this filter has to be able to say "Part and H1" at once.
 */
.kind-filter {
  display: flex;
  flex-wrap: wrap;
  gap: 0.15rem;
  /* Sits outside .headline-controls, so it repeats that block's inset to line
     up with the grouping buttons and the range field above it. */
  padding: 0 0.5rem 0.3rem;
}

.kind-chip {
  /*
   * Natural width, never stretched: with eight chips wrapping onto two lines,
   * letting them grow would blow the two left over on the second line up to
   * half the sidebar each.
   */
  flex: 0 0 auto;
  min-width: 1.75rem;
  padding: 0 0.3rem;
  border: 1px solid var(--color-border, #dee2e6);
  border-radius: 0.2rem;
  background: none;
  color: var(--color-text-muted, #6c757d);
  font: inherit;
  font-size: 0.7rem;
  line-height: 1.4rem;
  cursor: pointer;
}

.kind-chip:hover {
  border-color: var(--sl-color-primary-400, #93c5fd);
}

.kind-chip-active {
  background-color: var(--sl-color-primary-200, #bfdbfe);
  border-color: var(--sl-color-primary-400, #93c5fd);
  color: var(--color-text, #212529);
}

.group-label {
  padding: 0.3rem 0.5rem 0.1rem;
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--color-text-dimmed, #6c757d);
}
</style>
