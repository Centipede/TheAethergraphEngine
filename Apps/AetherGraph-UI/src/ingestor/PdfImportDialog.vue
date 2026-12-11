<template>
  <sl-dialog
      :open="open"
      :label="dialogLabel"
      class="pdf-dialog"
      @sl-request-close="onRequestClose"
  >
    <!-- Step 1: choose a PDF -->
    <template v-if="!probe">
      <p v-if="!available" class="pdf-unavailable">
        {{ availabilityError || 'PDF import is unavailable.' }}
      </p>

      <template v-else>
        <label class="pdf-field">
          Source PDF
          <small>Uploaded once and kept, so you can re-render without uploading again.</small>
          <input
              ref="fileInputRef"
              type="file"
              accept=".pdf,application/pdf"
              :disabled="isUploading"
              @change="onFileChosen"
          >
        </label>

        <p v-if="sources.length" class="pdf-field">
          <span class="pdf-label">Already in this project</span>
          <span class="pdf-source-list">
            <sl-button
                v-for="name in sources"
                :key="name"
                size="small"
                :disabled="isUploading"
                @click="useExistingSource(name)"
            >{{ name }}</sl-button>
          </span>
        </p>

        <p v-if="isUploading" class="pdf-busy">
          <sl-spinner></sl-spinner>
          Reading the PDF…
        </p>
      </template>
    </template>

    <!-- Step 2: judge the render, then import -->
    <template v-else>
      <div class="pdf-layout">
        <div class="pdf-controls">
          <p class="pdf-summary">
            <strong>{{ probe.name }}</strong><br>
            {{ probe.page_count }} page{{ probe.page_count === 1 ? '' : 's' }},
            {{ pageSizeLabel }}<br>
            <span :class="textLayerClass">{{ textLayerLabel }}</span>
          </p>

          <label class="pdf-field">
            Resolution (DPI)
            <small>The OCR service assumes 320.</small>
            <input
                type="number"
                :min="PDF_DPI_MIN"
                :max="PDF_DPI_MAX"
                step="1"
                :value="form.dpi"
                @input="onDpiInput"
            >
          </label>

          <sl-radio-group
              label="Format"
              size="small"
              :value="form.format"
              @sl-change="onFormatChange"
          >
            <sl-radio-button value="png">PNG (lossless)</sl-radio-button>
            <sl-radio-button value="jpeg">JPEG (smaller)</sl-radio-button>
          </sl-radio-group>

          <sl-checkbox
              :checked="form.grayscale"
              @sl-change="onGrayscaleChange"
          >Render in grayscale</sl-checkbox>

          <sl-checkbox
              :checked="form.importText"
              :disabled="!probe.has_text_layer || !canExtractText"
              @sl-change="onImportTextChange"
          >Also import the PDF's text layer</sl-checkbox>
          <small v-if="probe.has_text_layer && !canExtractText" class="pdf-warn-text">
            {{ rendererLabel }} can see this text but cannot take it. Switch the
            PDF render backend to PDFium in Settings to import it; otherwise
            these pages will need OCR like any scan.
          </small>
          <small v-else-if="probe.has_text_layer" class="pdf-note">
            Whole pages only — these pages have no crop or hints yet. Once they
            do, Recognise can take the text again and respect them.
          </small>

          <div class="pdf-range">
            <label class="pdf-field">
              First page
              <input
                  type="number"
                  min="1"
                  :max="probe.page_count"
                  :value="form.fromPage"
                  @input="onFromInput"
              >
            </label>
            <label class="pdf-field">
              Last page
              <input
                  type="number"
                  min="1"
                  :max="probe.page_count"
                  :value="form.toPage"
                  @input="onToInput"
              >
            </label>
          </div>

          <label class="pdf-field">
            First page filename
            <small>
              Continues this project's numbering. The prefix and the number are
              taken from what you type.
            </small>
            <input
                type="text"
                :value="form.firstFilename"
                placeholder="side-437"
                @input="onFilenameInput"
            >
          </label>

          <p v-if="names" class="pdf-names" :class="{ 'pdf-names-bad': nameProblem }">
            <template v-if="names.error">{{ names.error }}</template>
            <template v-else-if="names.conflicts.length">
              {{ names.conflicts.length }} name{{ names.conflicts.length === 1 ? '' : 's' }}
              already exist: {{ names.conflicts.slice(0, 4).join(', ')
              }}{{ names.conflicts.length > 4 ? '…' : '' }}
            </template>
            <template v-else-if="names.count">
              {{ names.count }} page{{ names.count === 1 ? '' : 's' }}:
              <code>{{ names.first }}</code>
              <template v-if="names.count > 1"> … <code>{{ names.last }}</code></template>
            </template>
          </p>
        </div>

        <div class="pdf-preview">
          <div class="pdf-preview-head">
            <sl-button size="small" :disabled="previewPage <= 1" @click="stepPreview(-1)">‹</sl-button>
            <span>Preview page {{ previewPage }} of {{ probe.page_count }}</span>
            <sl-button
                size="small"
                :disabled="previewPage >= probe.page_count"
                @click="stepPreview(1)"
            >›</sl-button>
            <sl-button size="small" @click="refreshPreview">Re-render</sl-button>
          </div>

          <div class="pdf-preview-image">
            <img v-if="previewUrl" :src="previewUrl" alt="Rendered PDF page">
            <p v-else-if="previewError" class="pdf-names-bad">{{ previewError }}</p>
            <p v-else><sl-spinner></sl-spinner></p>
          </div>

          <details v-if="canExtractText" class="pdf-text-box" :open="probe.has_text_layer">
            <summary>Embedded text on this page</summary>
            <!-- Read-only: judging the PDF's own text is the point; editing it
                 belongs to the future TextMode, not here. -->
            <textarea readonly :value="previewText" rows="8"
                      placeholder="No embedded text on this page."></textarea>
          </details>
          <!-- Nothing to show: this renderer cannot read the text, so an empty
               box would read as "there is none", which is the wrong answer. -->
          <p v-else class="pdf-note">
            {{ rendererLabel }} cannot read a PDF's text, so there is nothing to
            show here.
          </p>
        </div>
      </div>
    </template>

    <!-- Progress -->
    <div v-if="job" class="pdf-progress">
      <sl-progress-bar
          :value="job.total_pages ? (job.processed_pages / job.total_pages) * 100 : 0"
      ></sl-progress-bar>
      <p>
        {{ job.status }} — {{ job.processed_pages }} of {{ job.total_pages }} pages
        <template v-if="job.error"><br><span class="pdf-names-bad">{{ job.error }}</span></template>
      </p>
    </div>

    <p v-if="errorMessage" class="pdf-names-bad">{{ errorMessage }}</p>

    <div slot="footer" class="pdf-footer">
      <sl-button
          v-if="probe && !isImporting"
          variant="primary"
          :disabled="!canImport"
          @click="startImport"
      >{{ importLabel }}</sl-button>

      <sl-button v-if="isImporting" variant="danger" @click="cancelImport">
        Cancel import
      </sl-button>

      <sl-button :disabled="isImporting" @click="close">Close</sl-button>
    </div>
  </sl-dialog>
</template>

<script setup lang="ts">
import {computed, inject, onUnmounted, reactive, ref, watch} from 'vue';
import {PDF_DPI_MAX, PDF_DPI_MIN} from '../types';
import type {
  PdfAvailability,
  PdfRenderBackend,
  PdfImageFormat,
  PdfImportJobStatus,
  PdfNamePreview,
  PdfProbe,
  PdfSettings,
} from '../types';

const props = defineProps<{
  open: boolean;
  machineName: string;
  /** Where imported pages land, mirroring the scan upload form. */
  mode: 'append' | 'insert-before' | 'insert-after';
  targetPageIndex: number | null;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  /** Imported pages changed the book; the workspace should reload. */
  (e: 'imported'): void;
}>();

const showError = inject<(msg: string) => void>('showError');

const available = ref(true);
const availabilityError = ref('');
/** Whether the active renderer can take a PDF's own text layer at all. */
const canExtractText = ref(false);
const backend = ref<PdfRenderBackend>('hayro');
const rendererLabel = computed(() => {
  switch (backend.value) {
    case 'pdfium':
      return 'PDFium';
    case 'microservice':
      return 'The microservice renderer';
    default:
      return 'Hayro';
  }
});
const sources = ref<string[]>([]);
const probe = ref<PdfProbe | null>(null);
const names = ref<PdfNamePreview | null>(null);
const job = ref<PdfImportJobStatus | null>(null);
const errorMessage = ref('');
const isUploading = ref(false);
const fileInputRef = ref<HTMLInputElement | null>(null);

const previewPage = ref(1);
const previewUrl = ref('');
const previewText = ref('');
const previewError = ref('');

const form = reactive({
  dpi: 320,
  format: 'png' as PdfImageFormat,
  grayscale: false,
  importText: false,
  fromPage: 1,
  toPage: 1,
  firstFilename: '',
});

let pollTimer: number | null = null;
let nameTimer: number | null = null;

const dialogLabel = computed(() => {
  if (props.mode === 'insert-before') return `Import PDF pages before page ${props.targetPageIndex}`;
  if (props.mode === 'insert-after') return `Import PDF pages after page ${props.targetPageIndex}`;
  return 'Append pages from PDF';
});

const isImporting = computed(() => job.value?.status === 'Running');

const nameProblem = computed(
    () => !!names.value && (!!names.value.error || names.value.conflicts.length > 0),
);

const canImport = computed(
    () => !!probe.value && !nameProblem.value && (names.value?.count ?? 0) > 0,
);

const importLabel = computed(() => {
  const count = names.value?.count ?? 0;
  if (!count) return 'Import';
  return `Import ${count} page${count === 1 ? '' : 's'}`;
});

/**
 * Say which kind of text a PDF carries, because the two are worth very
 * different things: born-digital text is exact, while an invisible layer is
 * someone else's OCR over a scan and is usually worth discarding.
 */
const textLayerLabel = computed(() => {
  // Promising that OCR may be unnecessary would be a lie on a renderer that
  // cannot reach the text, so say what is actually on offer.
  if (probe.value?.has_text_layer && !canExtractText.value) {
    return `Text layer present, but ${rendererLabel.value} cannot take it — `
        + 'these pages will need OCR.';
  }
  switch (probe.value?.text_layer) {
    case 'born':
      return 'Text layer present — OCR may already be unnecessary.';
    case 'ocr_invisible':
      return 'Invisible OCR layer — someone else\u2019s recognition, quality unknown. '
          + 'Read it in the preview before trusting it.';
    case 'mixed':
      return 'Mixed text — part typeset, part someone else\u2019s OCR. '
          + 'Check the preview page by page.';
    default:
      return 'No text layer — these pages will need OCR.';
  }
});

const textLayerClass = computed(() => {
  switch (probe.value?.text_layer) {
    case 'born':
      return 'pdf-has-text';
    case 'ocr_invisible':
    case 'mixed':
      return 'pdf-warn-text';
    default:
      return 'pdf-no-text';
  }
});

const pageSizeLabel = computed(() => {
  const first = probe.value?.pages[0];
  if (!first) return '';
  return `${first.width_px}×${first.height_px} px at ${probe.value?.dpi} DPI`;
});

const base = computed(() => `/api/projects/${props.machineName}/pdf`);

async function errorTextOf(resp: Response, fallback: string): Promise<string> {
  const text = await resp.text();
  try {
    const json = JSON.parse(text);
    if (json.error) return json.error as string;
  } catch {
    // Not JSON.
  }
  return text || fallback;
}

async function loadAvailability(): Promise<void> {
  try {
    const resp = await fetch('/api/pdf/availability');
    if (!resp.ok) return;
    const data = await resp.json() as PdfAvailability;
    available.value = data.available;
    canExtractText.value = data.can_extract_text;
    backend.value = data.backend;
    availabilityError.value = data.error ?? '';
  } catch (e) {
    console.error(e);
  }
}

/** Seed the render controls from the Settings page, so the saved defaults are
 *  what the user actually gets when the dialog opens. */
async function loadDefaults(): Promise<void> {
  try {
    const resp = await fetch('/api/settings');
    if (!resp.ok) return;
    const data = await resp.json() as { pdf?: PdfSettings };
    if (!data.pdf) return;
    form.dpi = Math.min(Math.max(data.pdf.default_dpi, PDF_DPI_MIN), PDF_DPI_MAX);
    form.format = data.pdf.default_format;
    form.grayscale = data.pdf.grayscale;
  } catch (e) {
    console.error(e);
  }
}

async function loadSources(): Promise<void> {
  try {
    const resp = await fetch(`${base.value}/sources`);
    if (resp.ok) sources.value = await resp.json() as string[];
  } catch (e) {
    console.error(e);
  }
}

async function onFileChosen(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;

  isUploading.value = true;
  errorMessage.value = '';
  try {
    const body = new FormData();
    body.append('source', file);
    const resp = await fetch(`${base.value}/sources`, {method: 'POST', body});
    if (!resp.ok) {
      errorMessage.value = await errorTextOf(resp, 'Upload failed.');
      return;
    }
    const source = await resp.json() as { name: string };
    await loadSources();
    await openSource(source.name);
  } catch (e) {
    console.error(e);
    errorMessage.value = 'Network error while uploading.';
  } finally {
    isUploading.value = false;
    if (fileInputRef.value) fileInputRef.value.value = '';
  }
}

async function useExistingSource(name: string): Promise<void> {
  isUploading.value = true;
  errorMessage.value = '';
  try {
    await openSource(name);
  } finally {
    isUploading.value = false;
  }
}

/** Probe a stored source and set up the controls from it. */
async function openSource(name: string): Promise<void> {
  const resp = await fetch(`${base.value}/sources/${encodeURIComponent(name)}/probe?dpi=${form.dpi}`);
  if (!resp.ok) {
    errorMessage.value = await errorTextOf(resp, 'Could not read that PDF.');
    return;
  }
  const data = await resp.json() as PdfProbe;
  probe.value = data;
  form.fromPage = 1;
  form.toPage = data.page_count;
  form.firstFilename = data.suggested_first_filename;
  // Only offer to take the text when it is the typesetter's own -- and only
  // when the active renderer can actually get at it.
  form.importText = canExtractText.value && data.text_layer === 'born';
  previewPage.value = 1;
  void refreshPreview();
  void refreshNames();
}

function clampPage(value: number): number {
  const count = probe.value?.page_count ?? 1;
  if (Number.isNaN(value)) return 1;
  return Math.min(Math.max(value, 1), count);
}

function onDpiInput(event: Event): void {
  const raw = parseInt((event.target as HTMLInputElement).value, 10);
  form.dpi = Number.isNaN(raw) ? 320 : Math.min(Math.max(raw, PDF_DPI_MIN), PDF_DPI_MAX);
}

function onFormatChange(event: Event): void {
  form.format = (event.target as HTMLInputElement).value as PdfImageFormat;
}

function onGrayscaleChange(event: Event): void {
  form.grayscale = (event.target as HTMLInputElement & { checked: boolean }).checked;
}

function onImportTextChange(event: Event): void {
  form.importText = (event.target as HTMLInputElement & { checked: boolean }).checked;
}

function onFromInput(event: Event): void {
  form.fromPage = clampPage(parseInt((event.target as HTMLInputElement).value, 10));
  if (form.toPage < form.fromPage) form.toPage = form.fromPage;
}

function onToInput(event: Event): void {
  form.toPage = clampPage(parseInt((event.target as HTMLInputElement).value, 10));
  if (form.fromPage > form.toPage) form.fromPage = form.toPage;
}

function onFilenameInput(event: Event): void {
  form.firstFilename = (event.target as HTMLInputElement).value;
}

function stepPreview(delta: number): void {
  previewPage.value = clampPage(previewPage.value + delta);
  void refreshPreview();
}

/** Render the current preview page and fetch its embedded text. */
async function refreshPreview(): Promise<void> {
  if (!probe.value) return;
  const name = encodeURIComponent(probe.value.name);
  const page = previewPage.value - 1;

  previewError.value = '';
  // Revoke the previous blob so repeated re-renders do not leak.
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value);
  previewUrl.value = '';

  try {
    const query = `page=${page}&dpi=${form.dpi}&grayscale=${form.grayscale}`;
    const resp = await fetch(`${base.value}/sources/${name}/preview?${query}`);
    if (!resp.ok) {
      previewError.value = await errorTextOf(resp, 'Could not render that page.');
    } else {
      previewUrl.value = URL.createObjectURL(await resp.blob());
    }
  } catch (e) {
    console.error(e);
    previewError.value = 'Network error while rendering.';
  }

  // A renderer that cannot read text would only answer 501, and the box that
  // would show the answer is hidden anyway.
  if (!canExtractText.value) {
    previewText.value = '';
    return;
  }

  try {
    const resp = await fetch(`${base.value}/sources/${name}/text?page=${page}`);
    previewText.value = resp.ok ? (await resp.json()).text as string : '';
  } catch (e) {
    console.error(e);
    previewText.value = '';
  }
}

/** Ask the server what the import would be named, so the user sees it early. */
async function refreshNames(): Promise<void> {
  if (!probe.value) return;
  try {
    const resp = await fetch(`${base.value}/names`, {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({
        source: probe.value.name,
        first_page_filename: form.firstFilename,
        from_page: form.fromPage - 1,
        to_page: form.toPage - 1,
        format: form.format,
      }),
    });
    if (resp.ok) names.value = await resp.json() as PdfNamePreview;
  } catch (e) {
    console.error(e);
  }
}

// Echo the computed names as the user types, without a request per keystroke.
watch(
    () => [form.firstFilename, form.fromPage, form.toPage, form.format],
    () => {
      if (nameTimer) clearTimeout(nameTimer);
      nameTimer = window.setTimeout(() => void refreshNames(), 250);
    },
);

async function startImport(): Promise<void> {
  if (!probe.value) return;
  errorMessage.value = '';

  const body: Record<string, unknown> = {
    source: probe.value.name,
    from_page: form.fromPage - 1,
    to_page: form.toPage - 1,
    first_page_filename: form.firstFilename,
    dpi: form.dpi,
    format: form.format,
    grayscale: form.grayscale,
    import_text: form.importText,
  };
  if (props.mode === 'insert-before') body.before = props.targetPageIndex;
  if (props.mode === 'insert-after') body.after = props.targetPageIndex;

  try {
    const resp = await fetch(`${base.value}/import`, {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify(body),
    });
    if (!resp.ok) {
      const message = await errorTextOf(resp, 'Import could not be started.');
      errorMessage.value = message;
      showError?.(message);
      return;
    }
    job.value = await resp.json() as PdfImportJobStatus;
    startPolling();
  } catch (e) {
    console.error(e);
    errorMessage.value = 'Network error while starting the import.';
  }
}

async function pollJob(): Promise<void> {
  try {
    const resp = await fetch(`${base.value}/import`);
    if (resp.status === 404) {
      stopPolling();
      return;
    }
    if (!resp.ok) return;

    const data = await resp.json() as PdfImportJobStatus;
    job.value = data;

    if (data.status !== 'Running') {
      stopPolling();
      emit('imported');
      if (data.status === 'Failed' && data.error) {
        errorMessage.value = data.error;
      }
    } else {
      // Pages appear one at a time; let the page list follow along.
      emit('imported');
    }
  } catch (e) {
    console.error('Polling failed:', e);
  }
}

function startPolling(): void {
  if (pollTimer) return;
  pollTimer = window.setInterval(() => void pollJob(), 2000);
  void pollJob();
}

function stopPolling(): void {
  if (pollTimer) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
}

async function cancelImport(): Promise<void> {
  try {
    const resp = await fetch(`${base.value}/import`, {method: 'DELETE'});
    if (resp.ok) job.value = await resp.json() as PdfImportJobStatus;
  } catch (e) {
    console.error(e);
  } finally {
    stopPolling();
    emit('imported');
  }
}

function onRequestClose(event: Event): void {
  // An import in flight must be cancelled deliberately, not by clicking away.
  if (isImporting.value) {
    event.preventDefault();
    return;
  }
  close();
}

function close(): void {
  stopPolling();
  emit('close');
}

function reset(): void {
  stopPolling();
  if (nameTimer) clearTimeout(nameTimer);
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value);
  previewUrl.value = '';
  previewText.value = '';
  previewError.value = '';
  probe.value = null;
  names.value = null;
  job.value = null;
  errorMessage.value = '';
}

watch(
    () => props.open,
    (open) => {
      if (open) {
        reset();
        void loadDefaults();
        void loadAvailability();
        void loadSources();
      } else {
        reset();
      }
    },
);

onUnmounted(() => {
  stopPolling();
  if (nameTimer) clearTimeout(nameTimer);
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value);
});
</script>

<style scoped>
.pdf-dialog::part(panel) {
  width: min(96vw, 60rem);
  max-width: none;
}

.pdf-layout {
  display: grid;
  grid-template-columns: minmax(16rem, 22rem) 1fr;
  gap: 1rem;
  align-items: start;
}

@media (max-width: 55rem) {
  .pdf-layout {
    grid-template-columns: 1fr;
  }
}

.pdf-controls {
  display: grid;
  gap: 0.75rem;
}

.pdf-field {
  display: grid;
  gap: 0.25rem;
  font-weight: 600;
  font-size: 0.85rem;
}

.pdf-field small,
.pdf-summary {
  font-weight: 400;
  color: var(--color-text-muted);
}

.pdf-label {
  display: block;
  margin-bottom: 0.25rem;
}

.pdf-source-list {
  display: flex;
  flex-wrap: wrap;
  gap: 0.25rem;
}

.pdf-field input[type="text"],
.pdf-field input[type="number"],
.pdf-field input[type="file"] {
  padding: 0.5rem 0.625rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font: inherit;
  font-weight: 400;
}

.pdf-range {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0.5rem;
}

.pdf-names {
  font-size: 0.85rem;
  margin: 0;
}

.pdf-names code {
  background: var(--color-surface);
  padding: 0 0.25rem;
  border-radius: 0.25rem;
}

.pdf-names-bad {
  color: var(--color-danger, #c0392b);
}

.pdf-has-text {
  color: var(--color-success, #2d7a44);
}

.pdf-warn-text {
  color: var(--sl-color-warning-700, #b45309);
}

.pdf-note {
  display: block;
  margin: -0.25rem 0 0.25rem 0;
  color: var(--sl-color-neutral-500, #6b7280);
  font-size: 0.75rem;
  line-height: 1.35;
}

.pdf-no-text {
  color: var(--color-text-muted);
}

.pdf-unavailable {
  color: var(--color-danger, #c0392b);
  white-space: pre-wrap;
}

.pdf-busy {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.pdf-preview {
  display: grid;
  gap: 0.5rem;
  min-width: 0;
}

.pdf-preview-head {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.85rem;
}

.pdf-preview-image {
  display: flex;
  /* flex-start, not center: centring an item taller than an `overflow: auto`
     container puts the overflow above the scroll origin, so the top of the
     page becomes unreachable. */
  align-items: flex-start;
  justify-content: center;
  min-height: 18rem;
  max-height: 55vh;
  overflow: auto;
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
}

.pdf-preview-image img {
  max-width: 100%;
  height: auto;
  display: block;
}

.pdf-text-box textarea {
  width: 100%;
  box-sizing: border-box;
  font-family: ui-monospace, monospace;
  font-size: 0.75rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  padding: 0.5rem;
}

.pdf-footer {
  display: flex;
  justify-content: flex-end;
  gap: 0.5rem;
}

.pdf-progress {
  margin-top: 1rem;
  display: grid;
  gap: 0.375rem;
  font-size: 0.85rem;
}
</style>
