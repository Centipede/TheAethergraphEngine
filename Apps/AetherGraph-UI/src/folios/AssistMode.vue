<template>
  <PageWorkspace
      :machine-name="machineName"
      :project-name="projectName"
      :initial-page-stem="initialPageStem"
      :panels="panels"
      :page-list-columns="['name-or-scan', 'extras']"
      :show-crop-overlay="true"
      :flows="flows"
      :layouts="layouts"
      :hocr-level="'carea'"
      :show-layers="{ flow: true, layout: true }"
      :show-blocks="true"
      :palette="{ ...project?.editor_palette || DEFAULT_PALETTE, keepColor: 'rgba(0, 0, 0, 0.0)', discardColor: 'rgba(50, 50, 50, 0.35)'}"
  >
    <template #tools="{ selectedPages, currentPage }">
      <sl-button-group>
        <sl-button
            size="small"
            :disabled="!currentPage"
            @click="autoLayout(selectedPages, currentPage)"
        >
          Auto layout
        </sl-button>
        <sl-button
            size="small"
            :disabled="!currentPage"
            @click="autoFlow(selectedPages, currentPage)"
        >
          Auto flow
        </sl-button>
        <sl-button
            size="small"
            :loading="isSavingAll"
            @click="saveAllPages"
        >
          Save all
        </sl-button>
      </sl-button-group>

      <sl-details summary="Use MCP to assign layouts" class="mcp-help">
        <p>
          Layouts can be assigned by an agent over the MCP server, which is the way to do
          it until the layout system proper arrives.
        </p>
        <ol>
          <li>
            In the project <strong>Overview</strong>, give every layout a description
            saying which area of the page it occupies — &ldquo;the left-hand column of
            the text block&rdquo;, &ldquo;marginal notes outside the text block on the
            left&rdquo;. That prose is all the agent has to go on, so it is worth being
            precise about edges.
          </li>
          <li>
            Ask the agent for a range, for example
            <em>&ldquo;assign layouts to pages 11&ndash;100&rdquo;</em>. It works one
            page at a time and this screen follows along.
          </li>
          <li>
            By default it leaves CAREAs that already have a layout alone, so your own
            work is safe. Say <em>&ldquo;including the ones that already have a
            layout&rdquo;</em> if you want it to overwrite them.
          </li>
          <li>
            It can also <strong>merge</strong> CAREAs as it assigns them, the way the
            <em>merge</em> tick does in Edit mode — ask for it, for example
            <em>&ldquo;and consolidate each column into one CAREA&rdquo;</em>. It sees
            which CAREAs share a column and how far apart they sit, and it will tell you
            what it means to merge before it does. It refuses rather than guessing when
            merging would discard a layout or a flow you set, or would reorder the page.
          </li>
          <li>
            It stops at the first page it cannot finish and shows you that page in
            <strong>Edit</strong> mode. That normally means one CAREA has grabbed two
            areas at once — a margin together with a column, say. Fix the CAREAs by hand,
            or delete and rescan the page, then tell it to carry on.
          </li>
        </ol>
        <p class="mcp-help-note">
          You can always assign layouts yourself with the (Q) tool in Edit mode, and
          hand the rest back to the agent.
        </p>
      </sl-details>
    </template>

  </PageWorkspace>
</template>

<script setup lang="ts">
import { onMounted, onUnmounted, ref, computed } from 'vue';
import PageWorkspace from "../components/PageWorkspace.vue";
import { usePanelVisibilityContext } from '../composables/usePanelVisibility';
import { usePersistentPanels } from '../composables/usePersistentPanels';
import { provideHocrContext } from '../composables/useHocr';
import {DEFAULT_PALETTE, type Page, type Project} from '../types';

const props = defineProps<{
  machineName: string;
  projectName: string;
  initialPageStem?: string;
}>();

provideHocrContext();

const panels = usePersistentPanels('panels.assist', {
  'page-list': true,
  'page-strips': true,
  'page-canvas': false,
  'section-structure': false,
  'ocr-structure': false,
  tools: true,
  'structural-tree': false,
});

const { setActivePanels } = usePanelVisibilityContext();

const project = ref<Project | null>(null);
const flows = computed(() => project.value?.flows || []);
const layouts = computed(() => project.value?.layouts || []);
const isSavingAll = ref(false);

async function fetchProjectMetadata(): Promise<void> {
  try {
    const resp = await fetch(`/api/projects/${props.machineName}`);
    if (resp.ok) {
      const data = await resp.json() as Project;
      project.value = data;
    }
  } catch (e) {
    console.error('Failed to fetch project metadata:', e);
  }
}

onMounted(() => {
  setActivePanels(panels);
  void fetchProjectMetadata();
});
onUnmounted(() => setActivePanels(null));

const getStem = (p: Page) => p.scan.replace(/\.[^.]+$/, '');

async function autoLayout(selectedPages: Page[], currentPage: Page | null) {
  if (!currentPage) return;
  const stems = selectedPages.map(getStem);
  const currentStem = getStem(currentPage);
  await fetch(`/api/projects/${props.machineName}/pages/${currentStem}/auto-layout`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ stems })
  });
}

async function autoFlow(selectedPages: Page[], currentPage: Page | null) {
  if (!currentPage) return;
  const stems = selectedPages.map(getStem);
  const currentStem = getStem(currentPage);
  await fetch(`/api/projects/${props.machineName}/pages/${currentStem}/auto-flow`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ stems })
  });
}

async function saveAllPages() {
  isSavingAll.value = true;
  try {
    const resp = await fetch(`/api/projects/${props.machineName}/pages/save-all`, {
      method: 'POST'
    });
    if (resp.ok) {
      const result = await resp.json();
      console.log('Save all pages result:', result);
      alert(`Successfully saved all pages.\nSuccess: ${result.success_count}\nFailures: ${result.failure_count}`);
    } else {
      console.error('Failed to save all pages');
      alert('Failed to save all pages');
    }
  } catch (e) {
    console.error('Error saving all pages:', e);
    alert('Error saving all pages');
  } finally {
    isSavingAll.value = false;
  }
}
</script>

<style scoped>
.mcp-help {
  margin-top: 0.75rem;
  font-size: 0.8125rem;
}

.mcp-help p {
  margin: 0 0 0.5rem;
  line-height: 1.45;
}

.mcp-help ol {
  margin: 0;
  padding-left: 1.25rem;
  display: grid;
  gap: 0.5rem;
  line-height: 1.45;
}

.mcp-help-note {
  margin: 0.75rem 0 0;
  color: var(--color-text-muted);
}
</style>
