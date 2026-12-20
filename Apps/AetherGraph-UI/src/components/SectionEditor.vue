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
      <div class="info-row">
        <span class="info-label">read-only</span>
        <span class="info-value">Both are walked from the tree, never typed.</span>
      </div>
    </div>

    <div v-if="problems.length" class="editor-problems">
      <div v-for="problem in problems" :key="problem.kind" class="editor-problem">
        <sl-icon name="exclamation-triangle-fill"></sl-icon>
        <span>{{ problem.message }}</span>
      </div>
    </div>

    <sl-input
        label="path_id"
        size="small"
        :value="draft.path_id"
        help-text="The machine name, unique among its siblings. Renaming it moves this section's address and every descendant's."
        @sl-input="draft.path_id = inputValue($event)"
    ></sl-input>

    <sl-input
        label="number_code"
        size="small"
        :value="draft.number_code"
        :disabled="row.is_default_flow"
        :help-text="codeHelp"
        @sl-input="draft.number_code = inputValue($event)"
    ></sl-input>

    <sl-input
        label="title"
        size="small"
        :value="draft.title"
        help-text="The whole headline as the book prints it."
        @sl-input="draft.title = inputValue($event)"
    ></sl-input>

    <sl-input
        label="pure_title"
        size="small"
        :value="draft.pure_title"
        help-text="The name alone. Leave empty where the book numbers a section without naming it."
        @sl-input="draft.pure_title = inputValue($event)"
    ></sl-input>

    <sl-input
        label="title_prefix"
        size="small"
        :value="draft.title_prefix"
        help-text="The printed designation. Normally composed from the level's word and the code — fill it in only where the book breaks its own pattern."
        @sl-input="draft.title_prefix = inputValue($event)"
    ></sl-input>

    <div class="editor-field">
      <label class="editor-field-label">subsections</label>
      <sl-radio-group
          size="small"
          :value="draft.subsection_type"
          @sl-change="draft.subsection_type = inputValue($event) as SubsectionType"
      >
        <sl-radio-button value="sections">Sections</sl-radio-button>
        <sl-radio-button value="flows">Flows</sl-radio-button>
      </sl-radio-group>
      <div class="editor-field-help">
        Switching to flows is not a relabelling: it creates this book's default
        track and moves the existing children down into it, which changes their
        path_full and no coded path.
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
.section-editor {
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

.editor-field-label {
  display: block;
  font-size: 0.8rem;
  margin-bottom: 0.25rem;
}

.editor-field-help {
  font-size: 0.72rem;
  color: var(--color-text-muted, #6c757d);
  margin-top: 0.3rem;
}

.editor-actions {
  display: flex;
  gap: 0.4rem;
}
</style>
