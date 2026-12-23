<template>
  <div v-if="!row" class="section-editor-empty">
    Pick a row to edit its properties.
  </div>

  <div v-else class="section-editor">
    <div class="editor-head">
      <span class="editor-kind">{{ row.is_flow ? 'flow' : row.section.kind }}</span>
      <span class="editor-name">{{ row.section.title || row.section.path_id }}</span>
    </div>

    <!-- Derived, so shown and not offered. Both change when a section is
         reparented or renumbered and never by being typed into: path_full is
         composed from the path_ids above, path_coded from the codes. -->
    <div class="info-panel">
      <div class="info-row">
        <span class="info-label">path_full</span>
        <span class="info-value">{{ row.path_full }}</span>
      </div>
      <div class="info-row">
        <span class="info-label">path_coded</span>
        <span class="info-value">{{ row.path_coded || '—' }}</span>
      </div>
      <!-- The anchor: which heading on which page this section was made from.
           Derived in the other direction from the paths -- it comes from the
           page rather than from the tree -- but just as much not typed here,
           and the one fact that says whether a headline was filed where it was
           meant to be. -->
      <div class="info-row">
        <span class="info-label">page</span>
        <span class="info-value">{{ row.section.headline?.page ?? '—' }}</span>
      </div>
      <div class="info-row">
        <span class="info-label">block_id</span>
        <span class="info-value">{{ row.section.headline?.block_id ?? '—' }}</span>
      </div>
      <div class="info-row">
        <span class="info-label">read-only</span>
        <span class="info-value">Walked from the tree and the page, never typed.</span>
      </div>
    </div>

    <div v-if="problems.length" class="editor-problems">
      <div v-for="problem in problems" :key="problem.kind" class="editor-problem">
        <sl-icon name="exclamation-triangle-fill"></sl-icon>
        <span>{{ problem.message }}</span>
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
      <label class="field-label" for="section-path-id">path_id</label>
      <div class="field-control">
        <sl-input
            id="section-path-id"
            size="small"
            :value="draft.path_id"
            @sl-input="draft.path_id = inputValue($event)"
        ></sl-input>
        <div class="field-help">
          The machine name, unique among its siblings. Renaming it moves this
          section's address and every descendant's.
        </div>
      </div>

      <label class="field-label" for="section-number-code">number_code</label>
      <div class="field-control">
        <sl-input
            id="section-number-code"
            size="small"
            :value="draft.number_code"
            :disabled="row.is_default_flow"
            @sl-input="draft.number_code = inputValue($event)"
        ></sl-input>
        <div class="field-help">{{ codeHelp }}</div>
      </div>

      <label class="field-label" for="section-title">title</label>
      <div class="field-control">
        <sl-input
            id="section-title"
            size="small"
            :value="draft.title"
            @sl-input="draft.title = inputValue($event)"
        ></sl-input>
        <div class="field-help">The whole headline as the book prints it.</div>
      </div>

      <label class="field-label" for="section-pure-title">pure_title</label>
      <div class="field-control">
        <sl-input
            id="section-pure-title"
            size="small"
            :value="draft.pure_title"
            @sl-input="draft.pure_title = inputValue($event)"
        ></sl-input>
        <div class="field-help">
          The name alone. Leave empty where the book numbers a section without
          naming it.
        </div>
      </div>

      <label class="field-label" for="section-title-prefix">title_prefix</label>
      <div class="field-control">
        <sl-input
            id="section-title-prefix"
            size="small"
            :value="draft.title_prefix"
            @sl-input="draft.title_prefix = inputValue($event)"
        ></sl-input>
        <div class="field-help">
          The printed designation. Normally composed from the level's word and
          the code — fill it in only where the book breaks its own pattern.
        </div>
      </div>

      <span class="field-label">subsections</span>
      <div class="field-control">
        <sl-radio-group
            size="small"
            :value="draft.subsection_type"
            @sl-change="draft.subsection_type = inputValue($event) as SubsectionType"
        >
          <sl-radio-button value="sections">Sections</sl-radio-button>
          <sl-radio-button value="flows">Flows</sl-radio-button>
        </sl-radio-group>
        <div class="field-help">
          Switching to flows is not a relabelling: it creates this book's
          default track and moves the existing children down into it, which
          changes their path_full and no coded path.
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
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, reactive, watch } from 'vue';
import type { SectionRow, StructureProblem, SubsectionType } from '../types';

const props = defineProps<{
  row: SectionRow | null;
  problems: StructureProblem[];
  saving: boolean;
}>();

const emit = defineEmits<{
  /**
   * Save the fields the operator actually changed.
   *
   * Only the changed ones: a field sent unchanged would be refused as
   * already-set anyway, and `reassign` is what makes the rest go through. The
   * operator retyping a value they can see on screen *is* the deliberate
   * overwrite that flag stands for, so the editor sends it.
   */
  save: [patch: Record<string, unknown>];
}>();

/**
 * The form's own copy. Shoelace inputs are uncontrolled, so editing writes
 * here and nothing reaches the tree until Save: a half-typed code would
 * otherwise fail validation on every keystroke.
 */
const draft = reactive({
  path_id: '',
  number_code: '',
  title: '',
  pure_title: '',
  title_prefix: '',
  subsection_type: 'sections' as SubsectionType,
});

function stored() {
  const section = props.row?.section;
  return {
    path_id: section?.path_id ?? '',
    number_code: section?.number_code ?? '',
    title: section?.title ?? '',
    pure_title: section?.pure_title ?? '',
    title_prefix: section?.title_prefix ?? '',
    subsection_type: section?.subsection_type ?? ('sections' as SubsectionType),
  };
}

function reset() {
  Object.assign(draft, stored());
}

watch(() => props.row?.path_full, reset, { immediate: true });
// A save answers with a fresh view, so the row object is replaced; pick up the
// stored values again rather than leaving the form showing the old ones.
watch(() => props.row, reset);

const isDirty = computed(() => {
  const current = stored();
  return (Object.keys(current) as (keyof typeof current)[])
      .some(key => current[key] !== draft[key]);
});

const codeHelp = computed(() => {
  if (props.row?.is_default_flow) {
    return 'The default track carries no code at all — that is what makes it transparent.';
  }
  return 'The bare code: IV, never "Chapter IV". Codes are joined with dots.';
});

function inputValue(event: Event): string {
  return (event.target as HTMLInputElement).value;
}

/** What Enter in a field does: Save, when there is anything to save. */
function saveIfDirty() {
  if (isDirty.value && !props.saving) save();
}

function save() {
  const current = stored();
  const patch: Record<string, unknown> = { reassign: true };
  for (const key of ['path_id', 'number_code', 'title', 'pure_title', 'title_prefix'] as const) {
    if (current[key] !== draft[key]) patch[key] = draft[key];
  }
  if (current.subsection_type !== draft.subsection_type) {
    patch.subsection_type = draft.subsection_type;
  }
  emit('save', patch);
}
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

.editor-actions {
  display: flex;
  gap: 0.4rem;
}
</style>
