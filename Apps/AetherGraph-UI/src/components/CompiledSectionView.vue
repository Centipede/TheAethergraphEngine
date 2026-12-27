<template>
  <div class="compiled-section">

    <div v-if="!pathFull" class="compiled-empty">
      Pick a section on the left to read it.
    </div>

    <div v-else-if="unmapped" class="compiled-empty">
      <p><strong>{{ pathFull }}</strong> has no mapping.</p>
      <p class="compiled-note">
        Either nothing has derived one yet, or the section holds no blocks of its
        own — a parent above its chapters, or a track nothing is filed under.
        Saving the structure derives the mappings for a book that has sections.
      </p>
    </div>

    <!-- What the compile just wrote, over the reading rather than instead of
         it: the operator goes back to the prose with one click and compiles
         again. -->
    <template v-else-if="report">
      <div class="compiled-head">
        <span class="compiled-path">{{ report.written_to }}</span>
        <span class="compiled-count">
          {{ report.images_written }} picture{{ report.images_written === 1 ? '' : 's' }}
        </span>
        <div style="flex: 1"></div>
        <sl-button size="small" variant="text" @click="emit('dismiss-report')">
          Back to reading
        </sl-button>
      </div>
      <pre class="compiled-markdown">{{ report.markdown }}</pre>
    </template>

    <template v-else-if="section">
      <div class="compiled-head">
        <span class="compiled-path">{{ section.path_full }}</span>
        <span class="compiled-count">
          {{ section.blocks.length }} block{{ section.blocks.length === 1 ? '' : 's' }}
        </span>
        <span class="compiled-count">{{ pageRange }}</span>
      </div>

      <p v-if="section.unreadable_pages?.length" class="compiled-warning">
        No readable hOCR for {{ section.unreadable_pages.join(', ') }}.
      </p>

      <!-- One logical block per entry, which is the thing being checked: a
           paragraph that ran over a page turn is one block here and two on the
           pages, and the runs beside it say which two. -->
      <article
          v-for="(block, index) in section.blocks"
          :key="index"
          class="compiled-block"
          :class="`is-${block.type}`"
      >
        <div class="compiled-runs">
          <span
              v-for="run in block.runs"
              :key="run.page"
              class="compiled-run"
              :class="{ 'has-missing': run.missing?.length }"
              :title="runTitle(run)"
          >{{ run.page }} · {{ run.textblocks.join(', ') }}</span>
          <span v-if="block.type !== 'paragraph'" class="compiled-kind">{{ block.type }}</span>
        </div>

        <h3 v-if="block.type === 'heading'" class="compiled-heading">
          {{ block.text || '(no words)' }}
        </h3>
        <div v-else-if="block.type === 'image'" class="compiled-image">
          Image block — compiling cuts it out of the scan.
        </div>
        <p v-else class="compiled-text">{{ block.text || '(no words)' }}</p>
      </article>

      <div v-if="!section.blocks.length" class="compiled-empty">
        The mapping holds no blocks.
      </div>
    </template>

    <div v-else class="compiled-empty">Reading…</div>

  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import type { CompileReport, CompiledRun, CompiledSection } from '../types';

/**
 * One section, read back out of the pages its mapping names.
 *
 * Two things, in one pane. Mostly it shows the mapping made legible — the
 * blocks joined into paragraphs in the order the section reads them, with the
 * `page · block_id` runs that made each one still beside it. A bridge that
 * joined the wrong pair, a heading that swallowed the section below it or a
 * track filed under the wrong chapter shows up here as prose, which is the
 * thing that was impossible while the mapping was only files on disk.
 *
 * After a compile it shows what was written instead, until the operator asks
 * for the reading back. Same pane because it is the same section, and the
 * question being asked of the Markdown is the one being asked of the prose:
 * does this read as the book reads.
 */
const props = defineProps<{
  /** The section being shown, even before its text has arrived. */
  pathFull: string | null;
  section: CompiledSection | null;
  /** The section exists in the tree and has no mapping. Not an error. */
  unmapped: boolean;
  /** What the last compile wrote, if the operator has just run one. */
  report: CompileReport | null;
}>();

const emit = defineEmits<{ 'dismiss-report': [] }>();

const pageRange = computed(() => {
  const pages = props.section?.pages ?? [];
  if (!pages.length) return 'no pages';
  if (pages.length === 1) return `page ${pages[0]}`;
  return `pages ${pages[0]}–${pages[pages.length - 1]}`;
});

function runTitle(run: CompiledRun): string {
  const lines = [`page ${run.page}: ${run.textblocks.join(', ')}`];
  if (run.missing?.length) {
    lines.push(`not on the page any more: ${run.missing.join(', ')}`);
  }
  return lines.join('\n');
}
</script>

<style scoped>
.compiled-section {
  height: 100%;
  overflow-y: auto;
  padding: 1rem 1.25rem 3rem;
}

.compiled-head {
  display: flex;
  gap: 0.75rem;
  align-items: baseline;
  position: sticky;
  top: 0;
  padding-bottom: 0.5rem;
  background: var(--sl-color-neutral-0);
  border-bottom: 1px solid var(--sl-color-neutral-200);
}

.compiled-path {
  font-family: var(--sl-font-mono);
  font-weight: 600;
}

.compiled-count {
  font-size: 0.8rem;
  color: var(--sl-color-neutral-500);
}

.compiled-markdown {
  margin: 0.75rem 0 0;
  padding: 0.75rem;
  background: var(--sl-color-neutral-50);
  border: 1px solid var(--sl-color-neutral-200);
  border-radius: 4px;
  font-family: var(--sl-font-mono);
  font-size: 0.8rem;
  line-height: 1.5;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.compiled-warning {
  margin: 0.5rem 0;
  font-size: 0.85rem;
  color: var(--sl-color-warning-700);
}

.compiled-block {
  margin: 1.1rem 0;
}

.compiled-runs {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
  margin-bottom: 0.2rem;
}

.compiled-run {
  font-family: var(--sl-font-mono);
  font-size: 0.7rem;
  color: var(--sl-color-neutral-500);
  background: var(--sl-color-neutral-100);
  border-radius: 3px;
  padding: 0 0.3rem;
}

.compiled-run.has-missing {
  color: var(--sl-color-warning-700);
  background: var(--sl-color-warning-100);
}

.compiled-kind {
  font-size: 0.7rem;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--sl-color-neutral-500);
}

.compiled-text {
  margin: 0;
  line-height: 1.55;
}

.compiled-heading {
  margin: 0;
  font-size: 1.05rem;
}

.compiled-image {
  font-size: 0.85rem;
  color: var(--sl-color-neutral-500);
  border: 1px dashed var(--sl-color-neutral-300);
  border-radius: 4px;
  padding: 0.75rem;
}

.compiled-empty {
  padding: 1rem 0;
  color: var(--sl-color-neutral-500);
}

.compiled-note {
  font-size: 0.85rem;
  max-width: 48ch;
}
</style>
