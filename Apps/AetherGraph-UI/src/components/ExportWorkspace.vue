<template>
  <WorkspaceShell
      :panels="panels"
      :panes="PANES"
      :left-panels="LEFT_PANELS"
      :right-panels="RIGHT_PANELS"
  >

    <template #left>
      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('work-items')">
          Work ({{ workItemsPanelRef?.count ?? 0 }})
        </div>
      </div>
      <div
          class="workspace-sidebar-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('work-items') }"
      >
        <WorkItemsPanel
            ref="workItemsPanelRef"
            :machine-name="machineName"
            :pages="pages"
            :current-page-index="null"
        />
      </div>
    </template>

    <template #export-spine>
      <ExportSpine :rows="exports.spine.value"/>
    </template>

    <template #right>
      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('tools')">Tools</div>
        <div style="flex: 1"></div>
        <sl-icon-button
            name="arrow-clockwise"
            label="Re-read the book"
            :disabled="exports.loading.value"
            :class="{ 'icon-spinning': exports.loading.value }"
            @click="exports.load()"
        ></sl-icon-button>
      </div>
      <div
          class="workspace-tools-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('tools') }"
      >
        <div class="sidebar-content">

          <div class="info-panel">
            <div class="info-row">
              <span class="info-label">Sections</span>
              <span class="info-value">{{ exports.spine.value.length }}</span>
            </div>
            <div class="info-row">
              <span class="info-label">Compiled</span>
              <span class="info-value">{{ exports.compiled.value }}</span>
            </div>
            <div class="info-row">
              <span class="info-label">Not yet</span>
              <span class="info-value">{{ exports.missing.value.length }}</span>
            </div>
            <div class="info-row">
              <span class="info-label">Stale</span>
              <span class="info-value">{{ exports.stale.value.length }}</span>
            </div>
          </div>

          <p v-if="exports.error.value" class="tool-error">{{ exports.error.value }}</p>

          <!-- The two buttons, and the whole point of the screen. Both write
               the same text: the difference is whether a section's subsections
               are in its file or linked from it. -->
          <div class="tool-block">
            <div class="tool-title">Export</div>
            <div class="tool-buttons">
              <sl-button
                  size="small"
                  variant="primary"
                  :disabled="!exports.ready.value || !!exports.exporting.value"
                  :loading="exports.exporting.value === 'markdown-single'"
                  @click="exports.write('markdown-single')"
              >
                Markdown — one file
              </sl-button>
              <sl-button
                  size="small"
                  variant="primary"
                  :disabled="!exports.ready.value || !!exports.exporting.value"
                  :loading="exports.exporting.value === 'markdown-sections'"
                  @click="exports.write('markdown-sections')"
              >
                Markdown — sectioned
              </sl-button>
            </div>
            <p class="tool-note">
              One file is the whole book in reading order. Sectioned is one file
              per section, each ending in links to the sections below it, with
              an <code>index.md</code> as the way in.
            </p>
            <p class="tool-note">
              Both land in <code>exports/</code>, beside <code>projects/</code>,
              and each format's folder is rebuilt rather than added to.
            </p>
          </div>

          <!-- What the last export wrote. Kept beside the book rather than
               replacing it: the lists below name sections, and the table is
               where those sections are. -->
          <div v-if="exports.report.value" class="tool-block">
            <div class="tool-title">Written</div>
            <p class="tool-note tool-path">
              <code>{{ exports.report.value.written_to }}</code>
            </p>
            <p class="tool-note">
              {{ exports.report.value.files }}
              file{{ exports.report.value.files === 1 ? '' : 's' }},
              {{ exports.report.value.images }}
              picture{{ exports.report.value.images === 1 ? '' : 's' }},
              {{ exports.report.value.sections }} sections.
            </p>
            <p v-if="exports.report.value.missing?.length" class="tool-warn">
              Heading only, not compiled:
              {{ exports.report.value.missing.join(', ') }}
            </p>
            <p v-if="exports.report.value.stale?.length" class="tool-warn">
              Compiled before their pages last moved:
              {{ exports.report.value.stale.join(', ') }}
            </p>
            <p
                v-for="problem in exports.report.value.problems ?? []"
                :key="problem"
                class="tool-error"
            >
              {{ problem }}
            </p>
          </div>

          <!-- What the Bindery does not do, said before it is pressed rather
               than discovered from a thin export. -->
          <div class="tool-block">
            <div class="tool-title">Compiling</div>
            <p class="tool-note">
              The Bindery compiles nothing. It assembles what
              <em>Codex&nbsp;→&nbsp;Compile</em> has already written, a section
              at a time, so a section that has not been compiled contributes its
              heading and no text.
            </p>
            <p v-if="exports.missing.value.length" class="tool-warn">
              {{ exports.missing.value.length }}
              section{{ exports.missing.value.length === 1 ? '' : 's' }} still
              to compile.
            </p>
            <p class="tool-note">
              <em>Stale</em> means the pages or the tree moved after the compile:
              the text is in the export, but it is behind the book. Compiling
              that section again in the Codex clears it.
            </p>
          </div>

        </div>
      </div>
    </template>

  </WorkspaceShell>
</template>

<script setup lang="ts">
import { onMounted, ref } from 'vue';
import ExportSpine from './ExportSpine.vue';
import WorkItemsPanel from './WorkItemsPanel.vue';
import WorkspaceShell from './WorkspaceShell.vue';
import { useExport } from '../composables/useExport';
import type { Page, PanelId, PanelVisibility, WorkspacePane } from '../types';

/**
 * The Bindery's Export mode: the book as it stands, and the two buttons that
 * write it out.
 *
 * One pane, because there is one thing to look at. The table is the book's
 * spine — every section in reading order, and whether there is anything
 * compiled to export — and the tools panel is the export itself and the report
 * of what came out.
 *
 * Nothing here edits, picks or compiles. A row that is not ready is fixed in
 * the Codex, which is also the only place the operator can see the prose a
 * compilation holds; the Bindery's business starts once that is settled.
 */
const props = defineProps<{
  machineName: string;
  projectName: string;
  /** Null until the mode has registered its panels, as in every workspace. */
  panels: PanelVisibility | null;
}>();

const LEFT_PANELS: PanelId[] = ['work-items'];
const RIGHT_PANELS: PanelId[] = ['tools'];
const PANES: WorkspacePane[] = [{ id: 'export-spine' }];

const isPanelVisible = (panelId: PanelId) => props.panels ? props.panels[panelId] : false;
const togglePanel = (panelId: PanelId) => {
  if (props.panels) props.panels[panelId] = !props.panels[panelId];
};

const exports = useExport(() => props.machineName);
const pages = ref<Page[]>([]);
const workItemsPanelRef = ref<InstanceType<typeof WorkItemsPanel> | null>(null);

async function loadPages() {
  try {
    const resp = await fetch(`/api/projects/${props.machineName}/pages`);
    if (resp.ok) pages.value = (await resp.json()).pages ?? [];
  } catch (e) {
    console.error('Failed to read the page database in Export mode', e);
  }
}

onMounted(async () => {
  await Promise.all([exports.load(), loadPages()]);
});
</script>

<style scoped>
.tool-buttons {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 0.35rem;
}

/* A full path, and often a long one. It must break rather than run off the
   edge of the panel: an export the operator cannot read the location of is an
   export they cannot find. */
.tool-path {
  overflow-wrap: anywhere;
}

.tool-error {
  margin: 0.5rem 0;
  font-size: 0.85rem;
  color: var(--sl-color-danger-700);
  white-space: pre-wrap;
}

.tool-warn {
  margin: 0.5rem 0;
  font-size: 0.85rem;
  color: var(--sl-color-warning-700);
  overflow-wrap: anywhere;
}
</style>
