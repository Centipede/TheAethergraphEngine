<template>
  <div v-if="!rows.length" class="section-editor-empty">
    Pick a row to edit its properties. Shift-click or ⌘-click for several: the
    fields then stand for the whole pick, and a Save writes only what you typed.
  </div>

  <div v-else class="section-editor">
    <div class="editor-head">
      <span class="editor-kind">{{ headKind }}</span>
      <span class="editor-name">{{ headName }}</span>
    </div>

    <!-- Derived, so shown and not offered. Both change when a section is
         reparented or renumbered and never by being typed into: path_full is
         composed from the path_ids above, path_coded from the codes. Over a
         pick they elide, first and last in book order, as the fields do. -->
    <div class="info-panel">
      <div class="info-row">
        <span class="info-label">path_full</span>
        <span class="info-value">{{ describeValues(rows.map(r => r.path_full)) }}</span>
      </div>
      <div class="info-row">
        <span class="info-label">path_coded</span>
        <span class="info-value">{{ describeValues(rows.map(r => r.path_coded)) }}</span>
      </div>
      <!-- The anchor: which heading on which page this section was made from.
           Derived in the other direction from the paths -- it comes from the
           page rather than from the tree -- but just as much not typed here,
           and the one fact that says whether a headline was filed where it was
           meant to be. -->
      <div class="info-row">
        <span class="info-label">page</span>
        <span class="info-value">
          {{ describeValues(rows.map(r => r.section.headline?.page ?? '')) }}
        </span>
      </div>
      <div class="info-row">
        <span class="info-label">block_id</span>
        <span class="info-value">
          {{ describeValues(rows.map(r => r.section.headline?.block_id ?? '')) }}
        </span>
      </div>
      <div class="info-row">
        <span class="info-label">read-only</span>
        <span class="info-value">Walked from the tree and the page, never typed.</span>
      </div>
    </div>

    <div v-if="problems.length" class="editor-problems">
      <div
          v-for="problem in problems"
          :key="`${problem.path_full}:${problem.kind}`"
          class="editor-problem"
      >
        <sl-icon name="exclamation-triangle-fill"></sl-icon>
        <!-- Named over a pick: with ten sections in the pane, which of them is
             at fault is the first thing to say. -->
        <span>
          <strong v-if="isPick">{{ problem.path_full }}</strong>
          {{ problem.message }}
        </span>
      </div>
    </div>

    <!-- Names down the left, fields down the right. Shoelace's own label sits
         above its field, which in a narrow pane stacks ten rows of label and
         box into one column nobody can scan; the names are the index into this
         form, so they get a column of their own. -->
    <!-- Enter saves, because Tab now hands the keyboard back to the table
         rather than walking on to the Save button: without this the form
         could be typed into but not committed without the pointer. -->
    <div class="field-grid" @keydown.enter.prevent="saveIfDirty">
      <template v-for="field in TEXT_FIELDS" :key="field">
        <label class="field-label" :for="`section-${field}`">{{ field }}</label>
        <div class="field-control">
          <sl-input
              :id="`section-${field}`"
              size="small"
              :class="stateClass(field)"
              :value="draft[field]"
              :placeholder="placeholderOf(field)"
              :disabled="field === 'number_code' && allDefaultFlows"
              @sl-input="typed(field, inputValue($event))"
          ></sl-input>
          <div v-if="siblingWarning && UNIQUE_FIELDS.includes(field) && touched[field]"
               class="field-warning">
            {{ siblingWarning }}
          </div>
          <div class="field-help">{{ helpText[field] }}</div>
        </div>
      </template>

      <span class="field-label">subsections</span>
      <div class="field-control">
        <sl-radio-group
            size="small"
            :class="stateClass('subsection_type')"
            :value="draft.subsection_type"
            @sl-change="typed('subsection_type', inputValue($event) as SubsectionType)"
        >
          <sl-radio-button value="sections">Sections</sl-radio-button>
          <sl-radio-button value="flows">Flows</sl-radio-button>
        </sl-radio-group>
        <div class="field-help">
          Switching to flows is not a relabelling: it creates this book's
          default track and moves the existing children down into it, which
          changes their path_full and no coded path.
          <template v-if="isPick">
            Over {{ rows.length }} sections, that is {{ rows.length }} tracks.
          </template>
        </div>
      </div>
    </div>

    <div class="editor-actions">
      <sl-button size="small" variant="primary" :disabled="!isDirty || saving" @click="save">
        Save
      </sl-button>
      <sl-button size="small" :disabled="!isDirty || saving" @click="reset">
        Revert
      </sl-button>
      <span v-if="isDirty" class="editor-pending">
        {{ touchedFields.join(', ') }} → {{ rows.length }}
        {{ rows.length === 1 ? 'section' : 'sections' }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, reactive, watch } from 'vue';
import type { SectionRow, StructureProblem, SubsectionType } from '../types';
import { commonValue, describeValues, elideValues } from '../utils/fieldValues';

/**
 * The properties of the picked sections -- one of them, or the whole pick.
 *
 * Editing many at once is the point rather than a convenience: a book files
 * `notes` under each of forty chapters, and naming each one by hand is forty
 * chances to type something else. The pane therefore stands for the pick, and
 * everything below follows from one rule -- *a field is written only where
 * someone typed into it*. Nothing is inferred from what a box happens to show,
 * because over a pick a box can only ever show a summary.
 *
 * So each field carries a `touched` flag beside its draft value, and a Save
 * sends exactly the touched ones. The alternative, diffing the draft against
 * the stored values, cannot work here: with the values differing there is no
 * single stored value to diff against, and it would also drop the deliberate
 * case of retyping a value one section already has so that the other twenty
 * get it too.
 */
const props = defineProps<{
  /** The pick, in book order. Empty when nothing is picked. */
  rows: SectionRow[];
  /** Every problem on every picked section. */
  problems: StructureProblem[];
  saving: boolean;
}>();

const emit = defineEmits<{
  /**
   * Save the fields the operator actually typed into, for every picked row.
   *
   * Only those fields: a field sent unchanged would be refused as already-set
   * anyway, and `reassign` is what makes the rest go through. The operator
   * typing over a value they can see on screen *is* the deliberate overwrite
   * that flag stands for, so the editor sends it.
   */
  save: [patch: Record<string, unknown>];
}>();

/** The text fields, in the order the form shows them. */
const TEXT_FIELDS = [
  'path_id',
  'number_code',
  'title',
  'pure_title',
  'title_prefix',
] as const;
type TextField = typeof TEXT_FIELDS[number];
type Field = TextField | 'subsection_type';

/**
 * The fields that must be unique among siblings, and so cannot serve a pick
 * that holds siblings. See `siblingWarning`.
 */
const UNIQUE_FIELDS: readonly string[] = ['path_id', 'number_code'];

/** The help lines that never change. `number_code`'s depends on the pick. */
const HELP: Record<Exclude<TextField, 'number_code'>, string> = {
  path_id: 'The machine name, unique among its siblings. Renaming it moves this '
      + "section's address and every descendant's.",
  title: 'The whole headline as the book prints it.',
  pure_title: 'The name alone. Leave empty where the book numbers a section '
      + 'without naming it.',
  title_prefix: "The printed designation. Normally composed from the level's word "
      + 'and the code — fill it in only where the book breaks its own pattern.',
};

/**
 * The form's own copy. Shoelace inputs are uncontrolled, so editing writes
 * here and nothing reaches the tree until Save: a half-typed code would
 * otherwise fail validation on every keystroke.
 *
 * Over a pick, a field the sections agree on starts at that value -- editing a
 * shared prefix should not mean retyping it -- and one they differ over starts
 * empty, with the differing values in the placeholder where they cannot be
 * typed into by accident.
 */
const draft = reactive<Record<Field, string>>({
  path_id: '',
  number_code: '',
  title: '',
  pure_title: '',
  title_prefix: '',
  subsection_type: 'sections',
});

/** Which fields someone has typed into since the pick last changed. */
const touched = reactive<Record<Field, boolean>>({
  path_id: false,
  number_code: false,
  title: false,
  pure_title: false,
  title_prefix: false,
  subsection_type: false,
});

const isPick = computed(() => props.rows.length > 1);

/** One field's stored value on every picked section, in book order. */
function valuesOf(field: Field): string[] {
  return props.rows.map((row) => {
    if (field === 'subsection_type') return row.section.subsection_type;
    return row.section[field] ?? '';
  });
}

/** The value they all carry, or null where they differ. */
function sharedValue(field: Field): string | null {
  return commonValue(valuesOf(field));
}

function reset() {
  for (const field of [...TEXT_FIELDS, 'subsection_type'] as Field[]) {
    touched[field] = false;
    const shared = sharedValue(field);
    // A radio group with no value shows neither button pressed, which is how
    // 'they differ' reads for a pair of buttons.
    draft[field] = shared ?? '';
  }
}

function typed(field: Field, value: string) {
  draft[field] = value;
  touched[field] = true;
}

watch(() => props.rows.map(r => r.path_full).join('\n'), reset, { immediate: true });
// A save answers with a fresh view, so the rows are replaced; pick up the
// stored values again rather than leaving the form showing the old ones. A
// refused save replaces nothing, and the typing survives for a second try.
watch(() => props.rows, reset);

const touchedFields = computed(
    () => ([...TEXT_FIELDS, 'subsection_type'] as Field[]).filter(field => touched[field]),
);

const isDirty = computed(() => touchedFields.value.length > 0);

/**
 * What a field's text looks like: muted while it still stands for other
 * people's values, and marked once it stands for what this Save will write.
 */
function stateClass(field: Field): string {
  if (touched[field]) return 'field-edited';
  return isPick.value ? 'field-shared' : '';
}

/** Whether every picked row is a default flow, which carries no code at all. */
const allDefaultFlows = computed(() => props.rows.every(row => row.is_default_flow));

/** How many picked rows are default flows, for the code field's help line. */
const defaultFlowCount = computed(() => props.rows.filter(row => row.is_default_flow).length);

/**
 * The differing values, shown where the box is empty because there is no one
 * value to put in it.
 */
function placeholderOf(field: TextField): string {
  if (touched[field] || sharedValue(field) !== null) return '';
  return elideValues(valuesOf(field));
}

const codeHelp = computed(() => {
  if (allDefaultFlows.value) {
    return 'The default track carries no code at all — that is what makes it transparent.';
  }
  const bare = 'The bare code: IV, never "Chapter IV". Codes are joined with dots.';
  if (defaultFlowCount.value) {
    return `${bare} ${defaultFlowCount.value} of these are default tracks, which carry `
        + 'no code; they will come back under skipped.';
  }
  return bare;
});

const helpText = computed<Record<TextField, string>>(
    () => ({ ...HELP, number_code: codeHelp.value }),
);

/**
 * Why one name cannot serve this pick, when it cannot.
 *
 * `path_id` and `number_code` are unique among siblings, so a pick holding
 * siblings cannot take one value for both. The same name under *different*
 * parents -- `ch1.notes`, `ch2.notes` -- is the ordinary case and says nothing.
 * The server refuses the write either way; this only says so before the press.
 */
const siblingWarning = computed(() => {
  const byParent = new Map<string, number>();
  for (const row of props.rows) {
    const parent = row.parent_path_full ?? '';
    byParent.set(parent, (byParent.get(parent) ?? 0) + 1);
  }
  const siblings = [...byParent.values()].filter(count => count > 1)
      .reduce((sum, count) => sum + count, 0);
  if (!siblings) return '';
  return `${siblings} of these sections share a parent, and one path_id or code `
      + 'cannot serve them all — the whole save would be refused.';
});

function inputValue(event: Event): string {
  return (event.target as HTMLInputElement).value;
}

/** What Enter in a field does: Save, when there is anything to save. */
function saveIfDirty() {
  if (isDirty.value && !props.saving) save();
}

function save() {
  const patch: Record<string, unknown> = { reassign: true };
  for (const field of touchedFields.value) patch[field] = draft[field];
  emit('save', patch);
}

/**
 * The head: the pick's size, since no one title can name ten sections.
 */
const headKind = computed(
    () => elideValues(props.rows.map(row => row.is_flow ? 'flow' : row.section.kind)),
);

const headName = computed(() => {
  if (props.rows.length === 1) {
    const section = props.rows[0].section;
    return section.title || section.path_id;
  }
  return `${props.rows.length} sections`;
});
</script>

<style scoped>
/* Scrolls here rather than in the pane: the pane is `overflow: hidden`, and at
   40% of the workarea this column is the one that runs long. */
.section-editor {
  height: 100%;
  overflow-y: auto;
  box-sizing: border-box;
  padding: 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.section-editor-empty {
  padding: 1rem;
  font-size: 0.85rem;
  color: var(--color-text-muted, #6c757d);
}

.editor-head {
  display: flex;
  align-items: baseline;
  gap: 0.4rem;
  font-size: 0.95rem;
  font-weight: 600;
}

.editor-kind {
  font-size: 0.65rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--color-text-muted, #6c757d);
}

.editor-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.editor-problems {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.editor-problem {
  display: flex;
  gap: 0.4rem;
  align-items: flex-start;
  font-size: 0.8rem;
  padding: 0.4rem 0.5rem;
  border-radius: 0.25rem;
  background: var(--sl-color-warning-100);
  color: var(--sl-color-warning-800);
}

.field-grid {
  display: grid;
  grid-template-columns: 7.5rem 1fr;
  gap: 0.6rem;
  align-items: baseline;
}

.field-label {
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--color-text-muted, #6c757d);
  overflow-wrap: anywhere;
}

.field-control {
  min-width: 0;
}

.field-help {
  font-size: 0.72rem;
  line-height: 1.35;
  color: var(--color-text-muted, #6c757d);
  margin-top: 0.25rem;
}

.field-warning {
  font-size: 0.72rem;
  line-height: 1.35;
  margin-top: 0.25rem;
  color: var(--sl-color-warning-800);
}

/* Someone else's value, standing in for a pick: readable, and visibly not the
   operator's own typing. A field only ever writes what someone typed, and this
   is how a box says which of the two it is holding. */
sl-input.field-shared::part(input) {
  color: var(--color-text-muted, #6c757d);
}

/* Typed into: normal text, and a border that marks this field as part of what
   the next Save writes. */
sl-input.field-edited::part(input) {
  color: var(--sl-color-neutral-900);
  font-weight: 500;
}

sl-input.field-edited::part(base) {
  border-color: var(--sl-color-primary-600);
  box-shadow: inset 0 0 0 1px var(--sl-color-primary-600);
}

sl-radio-group.field-edited::part(form-control-input) {
  outline: 1px solid var(--sl-color-primary-600);
  outline-offset: 2px;
  border-radius: 0.25rem;
}

.editor-actions {
  display: flex;
  gap: 0.4rem;
  align-items: center;
}

/* What the press will do, spelled out: which fields, to how many sections. */
.editor-pending {
  font-size: 0.72rem;
  color: var(--sl-color-primary-700);
  overflow-wrap: anywhere;
}

/* A pane too narrow for two columns: the label goes back above its own field,
   which still reads in the right order. */
@media (max-width: 30rem) {
  .field-grid {
    grid-template-columns: 1fr;
    gap: 0.2rem;
  }

  .field-control {
    margin-bottom: 0.4rem;
  }
}
</style>
