<template>
  <WorkspaceShell
      :panels="panels"
      :panes="PANES"
      :left-panels="LEFT_PANELS"
      :right-panels="RIGHT_PANELS"
      split-key="split.codex-compile"
      :split-default="45"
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

    <template #section-table>
      <SectionTable
          :rows="visibleRows"
          :selected="EMPTY_SELECTION"
          :current-path="mappings.shownPath.value"
          :collapsed="collapsed"
          :problems-for="structure.problemsFor.value"
          :mappings="mappings.byPath.value"
          @row-click="row => mappings.show(row.path_full)"
          @toggle-fold="toggleFold"
      />
    </template>

    <template #compiled-section>
      <CompiledSectionView
          :path-full="mappings.shownPath.value"
          :section="mappings.section.value"
          :unmapped="mappings.unmapped.value"
      />
    </template>

    <template #right>
      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('tools')">Tools</div>
        <div style="flex: 1"></div>
        <sl-icon-button
            name="arrow-clockwise"
            label="Re-read the mappings"
            :disabled="busy"
            :class="{ 'icon-spinning': busy }"
            @click="reload"
        ></sl-icon-button>
      </div>
      <div
          class="workspace-tools-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('tools') }"
      >
        <div class="sidebar-content">

          <div class="info-panel">
            <div class="info-row">
              <span class="info-label">Sections mapped</span>
              <span class="info-value">{{ mappings.summaries.value.length }}</span>
            </div>
            <div class="info-row">
              <span class="info-label">Logical blocks</span>
              <span class="info-value">{{ mappings.totalBlocks.value }}</span>
            </div>
            <div class="info-row">
              <span class="info-label">Sections in tree</span>
              <span class="info-value">{{ structure.rows.value.length }}</span>
            </div>
          </div>

          <p v-if="mappings.error.value" class="tool-error">{{ mappings.error.value }}</p>

          <!-- What this screen is and is not. Worth saying plainly while the
               compiler does not exist: everything here is derived and read-only,
               and the operator's edits belong on the pages and in the tree. -->
          <div class="tool-block">
            <div class="tool-title">Reading, not compiling</div>
            <p v-if="!mappings.summaries.value.length" class="tool-note">
              This book has no mappings yet. They are derived on a structure
              save, so promoting a headline in <em>Structure</em> is what brings
              them into being.
            </p>
            <p v-else class="tool-note">
              Every paragraph here is joined from the blocks beside it, in the
              order the section reads them. The mapping is re-derived on every
              edit to a page or to the tree, so what the screen shows is what
              the book currently says — correcting it means editing the page in
              <em>Bridge</em> or the tree in <em>Structure</em>.
            </p>
            <p class="tool-note">
              Compiling itself — writing <code>compilations/</code> as json,
              markdown or html — is not built yet.
            </p>
          </div>

        </div>
      </div>
    </template>

  </WorkspaceShell>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import CompiledSectionView from './CompiledSectionView.vue';
import SectionTable from './SectionTable.vue';
import WorkItemsPanel from './WorkItemsPanel.vue';
import WorkspaceShell from './WorkspaceShell.vue';
import { useSectionMappings } from '../composables/useSectionMappings';
import { useStructureView } from '../composables/useStructureView';
import { visibleRows as foldRows } from '../utils/sectionTree';
import type { Page, PanelId, PanelVisibility, SectionRow, WorkspacePane } from '../types';

/**
 * The Codex's Compile mode: the tree on the left, the section it points at read
 * back as text on the right.
 *
 * Read-only on both sides, which is the honest state of the thing. A mapping is
 * derived from the pages and the tree, and nothing writes `compilations/` yet,
 * so there is no Compile button and no format to choose. What the screen is for
 * in the meantime is seeing whether the mapping is right at all: the blocks are
 * joined into paragraphs here, so a bridge that joined the wrong pair or a
 * heading that swallowed the section below it reads as prose rather than
 * hiding in a list of block ids.
 *
 * Two reads, kept apart on purpose.
 * [`useStructureView`](../composables/useStructureView.ts) owns the tree, as it
 * does in Structure mode, and
 * [`useSectionMappings`](../composables/useSectionMappings.ts) owns the derived
 * side. A section can sit in one and not the other — a parent above its
 * chapters holds no blocks — and that difference is itself worth seeing, so it
 * is not papered over by joining them into one list.
 */
const props = defineProps<{
  machineName: string;
  projectName: string;
  /** Null until the mode has registered its panels, as in every workspace. */
  panels: PanelVisibility | null;
}>();

const LEFT_PANELS: PanelId[] = ['work-items'];
const RIGHT_PANELS: PanelId[] = ['tools'];
const PANES: WorkspacePane[] = [
  { id: 'section-table', class: 'workspace-section-table-pane' },
  { id: 'compiled-section', class: 'workspace-compiled-section-pane' },
];

/** The table draws a selection; this screen has none, only a cursor. */
const EMPTY_SELECTION: ReadonlySet<string> = new Set();

const isPanelVisible = (panelId: PanelId) => props.panels ? props.panels[panelId] : false;
const togglePanel = (panelId: PanelId) => {
  if (props.panels) props.panels[panelId] = !props.panels[panelId];
};

const structure = useStructureView(() => props.machineName);
const mappings = useSectionMappings(() => props.machineName);
const pages = ref<Page[]>([]);
const workItemsPanelRef = ref<InstanceType<typeof WorkItemsPanel> | null>(null);

const busy = computed(() => structure.loading.value || mappings.loading.value);

// Folding, as in Structure mode and for the same reason: not persisted, because
// an edit in another mode moves the paths a restored fold would be holding.
const collapsed = ref<Set<string>>(new Set());
const visibleRows = computed(() => foldRows(structure.rows.value, collapsed.value));

function toggleFold(row: SectionRow) {
  const next = new Set(collapsed.value);
  if (next.has(row.path_full)) next.delete(row.path_full);
  else next.add(row.path_full);
  collapsed.value = next;
}

async function loadPages() {
  try {
    const resp = await fetch(`/api/projects/${props.machineName}/pages`);
    if (resp.ok) pages.value = (await resp.json()).pages ?? [];
  } catch (e) {
    console.error('Failed to read the page database in Compile mode', e);
  }
}

async function reload() {
  await Promise.all([structure.load(), mappings.reload()]);
}

onMounted(async () => {
  await Promise.all([structure.load(), mappings.load(), loadPages()]);
  // Open on the first section that has something to read, so the screen says
  // what it is for without a click. A book with no mappings opens empty, which
  // the tools panel explains.
  const first = mappings.summaries.value[0];
  if (first) await mappings.show(first.path_full);
});
</script>

<style scoped>
.tool-error {
  margin: 0.5rem 0;
  font-size: 0.85rem;
  color: var(--sl-color-danger-700);
  white-space: pre-wrap;
}
</style>
