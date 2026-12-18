<template>
  <PageWorkspace
      ref="workspaceRef"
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
    <template #tools="{ pages, selectedPages, filteredPages, currentPage }">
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

      <div class="inject-tool">
        <sl-button
            size="small"
            :loading="isInjecting"
            :disabled="isInjecting || !filteredPages.length"
            title="Add the headings already marked on these pages to the structure database"
            @click="injectHeadlines(filteredPages)"
        >
          Inject headlines
        </sl-button>
        <!-- Called from the template because the selection is a slot prop,
             which <script setup> cannot reach. O(pages) per sidebar render. -->
        <div class="inject-range">{{ describeSelection(pages, filteredPages) }}</div>
        <div class="inject-report" v-if="injectReport">{{ injectReport }}</div>
      </div>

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
          hand the rest back to the agent. If it starts improvising, tell it to read its
          layout guide first &mdash; the server has one, and it is meant to fetch it
          unasked.
        </p>
      </sl-details>

      <sl-details summary="Use MCP to assign flows" class="mcp-help">
        <p>
          Flows are assigned the same way, by an agent over the MCP server, but from
          different evidence: a flow is a reading stream rather than an area of the page.
        </p>
        <ol>
          <li>
            In the project <strong>Overview</strong>, describe every flow &mdash; what its
            content is and how it is set, not where it sits: &ldquo;the footnotes at the
            foot of the text block, smaller than the body and separated by a
            rule&rdquo;, &ldquo;picture captions, italic, directly under the
            image&rdquo;. The agent reads the CAREA's own text and block types against
            that prose, so say what the words in it look like.
          </li>
          <li>
            Ask the agent for a range, for example
            <em>&ldquo;assign flows to pages 11&ndash;100&rdquo;</em>. It works one page
            at a time and this screen follows along.
          </li>
          <li>
            By default it leaves CAREAs that already have a flow alone. Say
            <em>&ldquo;including the ones that already have a flow&rdquo;</em> if you
            want it to overwrite them.
          </li>
          <li>
            It can <strong>merge</strong> CAREAs as it assigns them, the way the
            <em>merge</em> tick does with the (W) tool &mdash; but two CAREAs sharing a
            column are not necessarily one stream, so it merges only where they are one
            stretch of one flow, and refuses rather than guessing when merging would
            discard a flow or a layout you set, or would reorder the page.
          </li>
          <li>
            Flows and layouts are two separate passes over a page. After a pass that
            merged anything, the agent reads the page again before the other pass,
            because the consumed CAREA ids are gone.
          </li>
        </ol>
        <p class="mcp-help-note">
          You can always assign flows yourself with the (W) tool in Edit mode, and hand
          the rest back to the agent. If it starts improvising, tell it to read its flow
          guide first &mdash; the server has one, and it is meant to fetch it unasked.
        </p>
      </sl-details>
    </template>

  </PageWorkspace>
</template>

<script setup lang="ts">
import { inject, onMounted, onUnmounted, ref, computed } from 'vue';
import PageWorkspace from "../components/PageWorkspace.vue";
import { usePanelVisibilityContext } from '../composables/usePanelVisibility';
import { usePersistentPanels } from '../composables/usePersistentPanels';
import { provideHocrContext } from '../composables/useHocr';
import { describeSelection } from '../utils/pageRanges';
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
  'work-items': false,
  'structural-tree': false,
});

const { setActivePanels } = usePanelVisibilityContext();
const showError = inject<(msg: string) => void>('showError');
const workspaceRef = ref<InstanceType<typeof PageWorkspace> | null>(null);

const project = ref<Project | null>(null);
const flows = computed(() => project.value?.flows || []);
const layouts = computed(() => project.value?.layouts || []);
const isSavingAll = ref(false);
const isInjecting = ref(false);
const injectReport = ref('');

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

/**
 * Add the headings already marked on these pages to the structure database.
 *
 * For a project whose headings were marked before the structure database kept
 * up with them. Reads the hOCR and writes only the structure database -- which
 * is what makes it safe to run on old work, unlike "Save all", which gets there
 * by rewriting every page.
 */
async function injectHeadlines(selection: Page[]) {
  if (!selection.length) return;
  isInjecting.value = true;
  injectReport.value = '';
  try {
    const resp = await fetch(`/api/projects/${props.machineName}/structure/headlines`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ stems: selection.map(getStem) }),
    });
    if (!resp.ok) {
      const text = await resp.text();
      const msg = text || `Failed to inject headlines: ${resp.statusText}`;
      injectReport.value = '';
      showError?.(msg);
      return;
    }
    const report = await resp.json() as InjectReport;
    injectReport.value = summariseInject(report);
    // The outline is loaded once on mount, so it has to be told.
    await workspaceRef.value?.loadStructureDb();
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e);
    showError?.(msg);
  } finally {
    isInjecting.value = false;
  }
}

interface InjectReport {
  pages_read: number;
  pages_skipped: number;
  headlines_added: number;
  headlines_removed: number;
  kinds_filled: number;
  sections_orphaned: number;
  sections_restored: number;
}

/**
 * The report in one line, naming only what actually happened.
 *
 * Listing every counter as zero would bury the one number that matters, and
 * "nothing to do" is a real and reassuring answer on a second run.
 */
function summariseInject(report: InjectReport): string {
  const parts: string[] = [];
  if (report.headlines_added) parts.push(`${report.headlines_added} added`);
  if (report.kinds_filled) parts.push(`${report.kinds_filled} levels filled in`);
  if (report.headlines_removed) parts.push(`${report.headlines_removed} removed`);
  if (report.sections_orphaned) parts.push(`${report.sections_orphaned} sections orphaned`);
  if (report.sections_restored) parts.push(`${report.sections_restored} sections restored`);
  // Not only pages without hOCR: the server also passes over a page that has
  // no name, or shares one with another page, because the structure database
  // is keyed by page name and could not find such a row again.
  if (report.pages_skipped) {
    parts.push(`${report.pages_skipped} skipped (no hOCR, or no usable name)`);
  }

  const read = `${report.pages_read} page${report.pages_read === 1 ? '' : 's'} read`;
  return parts.length ? `${read}: ${parts.join(', ')}.` : `${read}: nothing to do.`;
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
.inject-tool {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 0.25rem;
  margin-top: 0.5rem;
}

.inject-range,
.inject-report {
  font-size: 0.75rem;
  line-height: 1.35;
  color: var(--color-text-muted);
}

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
