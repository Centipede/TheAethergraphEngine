<!-- src/projects/agent/NotesEditor.vue -->
<template>
  <section class="notes-editor">
    <header class="editor-head">
      <div class="editor-title">
        <code class="file-path">{{ doc?.path ?? path }}</code>
        <span v-if="doc?.exists" class="muted when" :title="doc.modified ?? ''">
          written {{ formatWhen(doc.modified ?? '') }}
        </span>
        <span v-else-if="!loading" class="muted when">not written yet</span>
        <span v-if="dirty" class="dirty">unsaved</span>
      </div>

      <div class="editor-tools">
        <sl-button size="small" :loading="loading" @click="reload">
          <sl-icon slot="prefix" name="arrow-clockwise"></sl-icon>
          Reload
        </sl-button>
        <sl-button size="small" :disabled="!dirty || saving" @click="revert">
          Revert
        </sl-button>
        <sl-button
            size="small"
            variant="primary"
            :disabled="!dirty"
            :loading="saving"
            @click="onSave"
        >
          Save
        </sl-button>
      </div>
    </header>

    <p v-if="error" class="error-message">{{ error }}</p>

    <div v-if="conflict" class="conflict" role="alert">
      <p class="conflict-text">{{ conflict }}</p>
      <div class="conflict-tools">
        <sl-button size="small" @click="reload">Reload, drop my changes</sl-button>
        <sl-button size="small" variant="warning" :loading="saving" @click="onOverwrite">
          Save mine anyway
        </sl-button>
      </div>
    </div>

    <template v-if="!doc?.exists">
      <p v-if="hint" class="muted hint">{{ hint }}</p>
      <div v-if="template && !draft" class="start">
        <sl-button size="small" @click="startFromTemplate">Start the notes</sl-button>
        <span class="muted start-note">Nothing is written until you save.</span>
      </div>
    </template>

    <textarea
        v-model="draft"
        class="editor"
        spellcheck="false"
        :rows="rows"
        :placeholder="placeholder"
        :aria-label="`Markdown of ${doc?.path ?? path}`"
    ></textarea>
  </section>
</template>

<script setup lang="ts">
import { computed, toRef, watch } from 'vue';
import { useAgentNote } from '../../composables/useAgentFiles';
import { formatWhen } from '../../utils/workItems';
import type { NoteDoc } from '../../types/agent';

/**
 * One of the agent's Markdown files, read and edited as it is on disk.
 *
 * Plain source in a textarea, not a rendered view: this is a file the agent
 * reads back verbatim, and someone correcting what it believes about their book
 * is better served seeing exactly what it will see. The editor is deliberately
 * dumb -- no autosave, and a save that collides is handed back to the person.
 *
 * `initial` lets the page that already fetched the file hand it over instead of
 * this component fetching it a second time; everything after that -- reloads,
 * saves, conflicts -- is this component's own.
 */
const props = withDefaults(
    defineProps<{
      /** The API endpoint for this file: it answers GET and PUT. */
      url: string;
      /** Shown before the server has said where the file lives. */
      path?: string;
      /** A line about what the file is for, shown while it does not exist. */
      hint?: string;
      /**
       * A first draft offered on a file that does not exist yet.
       *
       * Put in the editor, not on disk: the file is still created by saving,
       * and a template nobody wanted is one Revert away.
       */
      template?: string;
      initial?: NoteDoc | null;
      rows?: number;
    }>(),
    { path: '', hint: '', template: '', initial: null, rows: 18 },
);

const emit = defineEmits<{ (e: 'saved', doc: NoteDoc): void }>();

const url = toRef(props, 'url');
const { doc, draft, dirty, loading, saving, error, conflict, load, save, revert, adopt } =
    useAgentNote(url);

watch(
    () => [props.url, props.initial] as const,
    ([, initial]) => {
      if (initial) {
        adopt(initial);
      } else {
        void load();
      }
    },
    { immediate: true },
);

const placeholder = computed(() =>
    doc.value?.exists ? '' : 'Nothing here yet — write the first note and save.',
);

async function onSave(): Promise<void> {
  const saved = await save();
  if (saved && doc.value) emit('saved', doc.value);
}

async function onOverwrite(): Promise<void> {
  const saved = await save(true);
  if (saved && doc.value) emit('saved', doc.value);
}

async function reload(): Promise<void> {
  await load();
}

function startFromTemplate(): void {
  draft.value = props.template;
}
</script>

<style scoped>
.notes-editor {
  display: grid;
  gap: 0.5rem;
}

.editor-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.editor-title {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 0.5rem;
}

.file-path {
  font-size: 0.8125rem;
}

.when {
  font-size: 0.8125rem;
}

.dirty {
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  color: #b45309;
}

.editor-tools {
  display: flex;
  gap: 0.5rem;
}

.editor {
  width: 100%;
  box-sizing: border-box;
  padding: 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: var(--sl-color-neutral-0, #fff);
  color: inherit;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.8125rem;
  line-height: 1.55;
  resize: vertical;
  tab-size: 2;
}

.conflict {
  display: grid;
  gap: 0.5rem;
  padding: 0.75rem;
  border: 1px solid #fcd34d;
  border-radius: 0.375rem;
  background: #fffbeb;
}

.conflict-text {
  margin: 0;
  font-size: 0.875rem;
  color: #92400e;
}

.conflict-tools {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.start {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
}

.start-note {
  font-size: 0.8125rem;
}

.hint {
  margin: 0;
  font-size: 0.875rem;
  line-height: 1.5;
}

.error-message {
  margin: 0;
  color: #dc2626;
}

.muted {
  color: var(--color-text-muted);
}
</style>
