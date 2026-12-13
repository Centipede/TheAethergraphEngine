<template>
  <PageWorkspace ref="workspaceRef"
                 :machine-name="machineName"
                 :project-name="projectName"
                 :initial-page-stem="initialPageStem"
                 :panels="panels"
                 hocr-level="block"
                 :show-crop-overlay="true"
                 :show-hints="true"
                 :palette="{ ...project?.editor_palette || DEFAULT_PALETTE, keepColor: 'rgba(0, 0, 0, 0.0)', discardColor: 'rgba(50, 50, 50, 0.35)'}"
                 :flows="flows"
                 :layouts="layouts"
  >

    <template #tools="{ selectionInfo, filteredPages, currentPage }">
      <div v-if="currentPage" class="crop-info-panel info-panel">
        <div class="info-row">
          <span class="info-label">Crop Top</span>
          <span class="info-value">{{ currentPage.crop_edges.top }}</span>
        </div>
        <div class="info-row">
          <span class="info-label">Crop Left</span>
          <span class="info-value">{{ currentPage.crop_edges.left }}</span>
        </div>
        <div class="info-row">
          <span class="info-label">Crop Right</span>
          <span class="info-value">{{ currentPage.crop_edges.right }}</span>
        </div>
        <div class="info-row">
          <span class="info-label">Crop Bottom</span>
          <span class="info-value">{{ currentPage.crop_edges.bottom }}</span>
        </div>
      </div>
      <sl-input
          label="OCR Language"
          size="small"
          :value="ocrLanguage"
          @sl-change="ocrLanguage = ($event.target as HTMLInputElement).value"
          style="margin-bottom: 0.5rem;"
      ></sl-input>

      <div v-if="jobStatus && jobStatus.status === 'Running'" class="job-progress">
        <div class="info-row">
          <span class="info-label">Progress</span>
          <span class="info-value">{{ jobStatus.processed_pages }} / {{ jobStatus.total_pages }}</span>
        </div>
        <sl-button
            size="small"
            variant="danger"
            @click="cancelJob"
            style="margin-top: 0.5rem; width: 100%;"
        >
          Cancel job
        </sl-button>
      </div>
      <template v-else>
        <sl-button
            size="small"
            variant="primary"
            :loading="isScanning"
            :disabled="isScanning || !selectionInfo"
            @click="scanPages(filteredPages)"
            style="width: 100%;"
        >
          Scan selected
        </sl-button>

        <div class="pdf-text-tool">
          <sl-button
              size="small"
              :loading="isScanning"
              :disabled="isScanning || !selectionInfo || !canTakeFromPdf(filteredPages)"
              @click="takeFromPdf(filteredPages)"
              style="width: 100%;"
          >
            {{ takeFromPdfLabel(filteredPages) }}
          </sl-button>
          <sl-checkbox
              size="small"
              :checked="ignoreDropcaps"
              :disabled="isScanning"
              @sl-change="ignoreDropcaps = ($event.target as HTMLInputElement).checked"
          >Ignore dropcaps</sl-checkbox>
          <p v-if="!pdfCanExtractText" class="tool-note">
            The {{ pdfRendererLabel }} renderer can rasterise a PDF but cannot
            read its own text. Switch the PDF render backend to PDFium in
            Settings to take it, or scan these pages instead.
          </p>
          <p v-else class="tool-note">
            Takes the characters straight from the PDF instead of recognising
            the image. The crop and any hints are respected, as they are for a
            scan.
          </p>
        </div>
      </template>

      <p v-if="scanError" class="scan-error">{{ scanError }}</p>

      <div v-if="scanResults.length" class="scan-results">
        <div
            v-for="r in scanResults"
            :key="r.scan"
            class="scan-result-row"
            :class="r.success ? 'ok' : 'fail'"
        >
          <span class="scan-result-icon">{{ r.success ? '✓' : '✗' }}</span>
          <span class="scan-result-name">{{ r.scan }}</span>
          <span v-if="r.error" class="scan-result-error">{{ r.error }}</span>
        </div>
      </div>
    </template>

  </PageWorkspace>
</template>

<script setup lang="ts">
import PageWorkspace from "../components/PageWorkspace.vue";

import {onMounted, onUnmounted, ref, inject, computed} from 'vue';
import {DEFAULT_PALETTE, type Page, type PdfAvailability, type Project} from '../types';
import { usePanelVisibilityContext } from '../composables/usePanelVisibility';
import { usePersistentPanels } from '../composables/usePersistentPanels';
import { provideHocrContext } from '../composables/useHocr';

const props = defineProps<{
  machineName: string;
  projectName: string;
  initialPageStem?: string;
}>();

const panels = usePersistentPanels('panels.recognise', {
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

provideHocrContext();

const workspaceRef = ref<InstanceType<typeof PageWorkspace> | null>(null);

// ── Scan state ───────────────────────────────────────────────────────
interface ScanPageResult {
  scan: string;
  success: boolean;
  error?: string
}

interface ScanConflict {
  pages: string[]
}

type JobState = 'Running' | 'Completed' | 'Failed' | 'Cancelled';

interface ScanJobStatus {
  total_pages: number;
  processed_pages: number;
  status: JobState;
  results: ScanPageResult[];
  error?: string;
}

const isScanning = ref(false);
const ocrLanguage = ref('eng');
const ignoreDropcaps = ref(false);
const scanResults = ref<ScanPageResult[]>([]);
const scanError = ref('');
const jobStatus = ref<ScanJobStatus | null>(null);
let pollInterval: number | null = null;

const project = ref<Project | null>(null);
const flows = computed(() => project.value?.flows || []);
const layouts = computed(() => project.value?.layouts || []);

async function fetchProjectMetadata(): Promise<void> {
  try {
    const resp = await fetch(`/api/projects/${props.machineName}`);
    if (resp.ok) {
      const data = await resp.json() as Project;
      project.value = data;
      if (data.ocr_language) {
        ocrLanguage.value = data.ocr_language;
      }
    }
  } catch (e) {
    console.error('Failed to fetch project metadata:', e);
  }
}


// ── Jobs ─────────────────────────────────────────────────────────────
//
// Two ways to get hOCR onto a page: recognise the image, or take the text out
// of the PDF it was rendered from. They have the same job shape -- progress,
// cancel, per-page results, the same 409 when a page has been edited -- so
// the machinery below is shared and only the endpoint and the body differ.
// The backend refuses to run both at once, since both rewrite `original.html`.
type JobKind = 'scan' | 'pdf-text';

const activeJob = ref<JobKind>('scan');

function jobUrl(kind: JobKind): string {
  return `/api/projects/${props.machineName}/pages/${kind}`;
}

/**
 * Say how many of the selected pages this can actually act on, so a disabled
 * button explains itself instead of just looking broken.
 */
function takeFromPdfLabel(pages: Page[]): string {
  // The renderer comes first: when it cannot read text at all, how many pages
  // came from a PDF is beside the point.
  if (!pdfCanExtractText.value) return `${pdfRendererLabel.value} cannot read PDF text`;
  const n = pdfBackedPages(pages).length;
  if (!pages.length) return 'Take from PDF';
  if (!n) return 'No PDF behind these pages';
  if (n === pages.length) return 'Take from PDF';
  return `Take from PDF (${n} of ${pages.length})`;
}

/** Whether this button can do anything at all with the current selection. */
function canTakeFromPdf(pages: Page[]): boolean {
  return pdfCanExtractText.value && pdfBackedPages(pages).length > 0;
}

/** Pages that came from a PDF, and so have a text layer to go back to. */
function pdfBackedPages(pages: Page[]): Page[] {
  return pages.filter(p => !!p.pdf_source);
}

/**
 * Whether the configured PDF renderer can take a text layer.
 *
 * Only PDFium can. Hayro needs no library and so is the default, but it has no
 * text-extraction API, and the server refuses this job outright on it -- better
 * to say so on the button than to let someone press it and read a 501.
 */
const pdfCanExtractText = ref(true);
const pdfRendererLabel = ref('PDF');

async function checkPdfTextSupport(): Promise<void> {
  try {
    const resp = await fetch('/api/pdf/availability');
    if (!resp.ok) return;
    const data = await resp.json() as PdfAvailability;
    pdfCanExtractText.value = data.can_extract_text;
    pdfRendererLabel.value = data.backend === 'pdfium' ? 'PDFium' : 'Hayro';
  } catch (e) {
    console.error(e);
  }
}

/**
 * Fetch one job's status without touching any shared state.
 *
 * Kept separate from `pollJobStatus` because startup probes both kinds across
 * awaits: if that probe assigned `activeJob` directly it could overwrite a job
 * the user started meanwhile, and the poll would then follow the wrong
 * endpoint and sit forever on a stale "Running".
 */
async function probeJob(kind: JobKind): Promise<ScanJobStatus | null> {
  try {
    const resp = await fetch(jobUrl(kind));
    return resp.ok ? await resp.json() as ScanJobStatus : null;
  } catch (e) {
    console.error('Job probe failed:', e);
    return null;
  }
}

async function pollJobStatus() {
  try {
    const resp = await fetch(jobUrl(activeJob.value));
    if (resp.ok) {
      const data = await resp.json() as ScanJobStatus;
      jobStatus.value = data;
      scanResults.value = data.results;

      if (data.status !== 'Running') {
        stopPolling();
        isScanning.value = false;
        void workspaceRef.value?.fetchHocrStatus();
        if (data.status === 'Failed' && data.error) {
          scanError.value = data.error;
        }
      }
    } else if (resp.status === 404) {
      stopPolling();
    }
  } catch (e) {
    console.error('Polling failed:', e);
  }
}

function startPolling() {
  if (pollInterval) return;
  pollInterval = window.setInterval(pollJobStatus, 2000);
  void pollJobStatus();
}

function stopPolling() {
  if (pollInterval) {
    clearInterval(pollInterval);
    pollInterval = null;
  }
}

async function cancelJob() {
  try {
    const resp = await fetch(jobUrl(activeJob.value), {
      method: 'DELETE'
    });
    if (resp.ok) {
      const data = await resp.json() as ScanJobStatus;
      jobStatus.value = data;
      stopPolling();
    }
  } catch (e) {
    console.error('Cancel failed:', e);
  }
}

function scanPages(pagesToScan: Page[], force = false): Promise<void> {
  return runJob('scan', pagesToScan, force);
}

/** Rebuild hOCR from the source PDF's own characters, not from recognition. */
function takeFromPdf(pages: Page[], force = false): Promise<void> {
  return runJob('pdf-text', pdfBackedPages(pages), force);
}

async function runJob(kind: JobKind, pagesToScan: Page[], force = false): Promise<void> {
  const indices = pagesToScan.map(p => p.index);
  if (!indices.length) return;

  activeJob.value = kind;
  isScanning.value = true;
  scanError.value = '';
  if (!force) {
    scanResults.value = [];
    jobStatus.value = null;
  }

  const body = kind === 'scan'
      ? {indices, force, language: ocrLanguage.value}
      : {indices, force, ignore_dropcaps: ignoreDropcaps.value};

  try {
    const resp = await fetch(jobUrl(kind), {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify(body),
    });

    if (resp.status === 409) {
      const payload = await resp.json() as ScanConflict & { error?: string };
      isScanning.value = false;
      // A 409 is either "another job is running" or "these pages have edits".
      if (!payload.pages) {
        const msg = payload.error ?? 'Another job is already running.';
        scanError.value = msg;
        showError?.(msg);
        return;
      }
      const what = kind === 'scan' ? 'Rescanning' : 'Taking the text from the PDF';
      const msg = `${payload.pages.length} page(s) have edits:\n${payload.pages.join(', ')}\n\n${what} will overwrite their originals. Continue?`;
      if (window.confirm(msg)) await runJob(kind, pagesToScan, true);
      return;
    }

    if (!resp.ok) {
      const text = await resp.text();
      let errorMsg = text;
      try {
        const json = JSON.parse(text);
        if (json.error) errorMsg = json.error;
      } catch (e) {
        // Not JSON
      }
      const finalMsg = errorMsg || `Job failed: ${resp.statusText}`;
      scanError.value = finalMsg;
      showError?.(finalMsg);
      isScanning.value = false;
      return;
    }

    const data = await resp.json() as ScanJobStatus;
    jobStatus.value = data;
    startPolling();
  } catch (e) {
    console.error(e);
    scanError.value = 'Network error.';
    isScanning.value = false;
  }
}

onMounted(async () => {
  setActivePanels(panels);
  void fetchProjectMetadata();
  void checkPdfTextSupport();

  // Either kind of job may have been left running by a reload, and the two
  // keep separate histories, so look for a live one before falling back to
  // whichever last reported.
  const seen: [JobKind, ScanJobStatus | null][] = [
    ['scan', await probeJob('scan')],
    ['pdf-text', await probeJob('pdf-text')],
  ];

  // The user may have started something while those were in flight; if so it
  // owns the panel and this probe must not touch it.
  if (isScanning.value) return;

  const live = seen.find(([, st]) => st?.status === 'Running');
  const chosen = live ?? seen.find(([, st]) => st !== null);
  if (!chosen) return;

  const [kind, status] = chosen;
  activeJob.value = kind;
  jobStatus.value = status;
  scanResults.value = status?.results ?? [];
  if (live) {
    isScanning.value = true;
    startPolling();
  }
});

onUnmounted(() => {
  setActivePanels(null);
  stopPolling();
});
</script>

<style>

.pdf-text-tool {
  margin-top: 0.75rem;
  padding-top: 0.75rem;
  border-top: 1px solid var(--sl-color-neutral-200, #e5e7eb);
  display: flex;
  flex-direction: column;
  gap: 0.375rem;
}

.tool-note {
  margin: 0;
  color: var(--sl-color-neutral-500, #6b7280);
  font-size: 0.75rem;
  line-height: 1.35;
}

.job-progress {
  margin-bottom: 0.75rem;
  padding: 0.5rem;
  border: 1px solid var(--sl-color-neutral-200);
  border-radius: var(--sl-border-radius-medium);
  background: var(--sl-color-neutral-50);
}

/* Scan results */
.scan-error {
  color: #dc2626;
  font-size: 0.8rem;
  margin: 0.5rem 0 0;
}

.scan-results {
  margin-top: 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  font-size: 0.8rem;
}

.scan-result-row {
  display: flex;
  align-items: baseline;
  gap: 0.35rem;
  flex-wrap: wrap;
}

.scan-result-icon {
  font-weight: 700;
  flex-shrink: 0;
}

.scan-result-row.ok .scan-result-icon {
  color: #16a34a;
}

.scan-result-row.fail .scan-result-icon {
  color: #dc2626;
}

.scan-result-name {
  color: var(--color-text-muted, #6c757d);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.scan-result-error {
  color: #dc2626;
  font-size: 0.75rem;
  width: 100%;
  padding-left: 1rem;
}

.crop-info-panel {
  margin-bottom: 0.75rem;
}
</style>
