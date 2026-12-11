<template>
  <main class="settings-layout">
    <h2>Settings</h2>

    <p v-if="errorMessage" class="error-message">
      {{ errorMessage }}
    </p>

    <p v-if="successMessage" class="success-message">
      {{ successMessage }}
    </p>

    <p v-if="isLoading" class="muted">
      Loading settings…
    </p>

    <form @submit.prevent="saveSettings">
      <div class="settings-groups">

        <!-- Keys are their own group: nothing here is about recognition. -->
        <section class="settings-card">
          <h3>API keys</h3>

          <div class="field-stack">
            <label for="openai_api_key">
              OpenAI
              <small v-if="settingsStatus.openai_api_key_set">stored — leave blank to keep</small>
            </label>
            <input
                id="openai_api_key"
                v-model="settingsForm.openai_api_key"
                type="text"
                name="openai_api_key"
                :placeholder="settingsStatus.openai_api_key_set ? '••••••••' : 'sk-...'"
                autocomplete="off"
            >

            <label for="perplexity_api_key">
              Perplexity
              <small v-if="settingsStatus.perplexity_api_key_set">stored — leave blank to keep</small>
            </label>
            <input
                id="perplexity_api_key"
                v-model="settingsForm.perplexity_api_key"
                type="text"
                name="perplexity_api_key"
                :placeholder="settingsStatus.perplexity_api_key_set ? '••••••••' : 'pplx-...'"
                autocomplete="off"
            >
          </div>
        </section>

        <div class="settings-stack">

          <section class="settings-card">
            <h3>Tesseract OCR</h3>

            <div class="field-stack">
              <label>Run OCR with</label>
              <div class="radio-stack">
                <label class="radio-label">
                  <input type="radio" v-model="ocrForm.backend" value="local">
                  Local Tesseract — this machine's CPU
                </label>
                <label class="radio-label">
                  <input type="radio" v-model="ocrForm.backend" value="microservice">
                  OCR microservice — a server's CPU
                </label>
              </div>

              <template v-if="ocrForm.backend === 'local'">
                <p class="status-line" :class="ocrLocalAvailable ? 'status-ok' : 'status-bad'">
                  {{ ocrLocalStatusText }}
                </p>

                <label for="ocr_local_command">
                  Tesseract binary
                  <small>Leave blank to use <code>tesseract</code> from the system path.</small>
                </label>
                <input
                    id="ocr_local_command"
                    v-model="ocrForm.local_command"
                    type="text"
                    name="ocr_local_command"
                    placeholder="tesseract"
                    autocomplete="off"
                >

                <label for="ocr_local_config">
                  Config file
                  <small>
                    Leave blank and AetherGraph writes its own, setting
                    <code>tessedit_create_hocr 1</code>,
                    <code>hocr_font_info 0</code> and
                    <code>user_defined_dpi 320</code>. Point this at a file to
                    pass your own parameters instead.
                  </small>
                </label>
                <input
                    id="ocr_local_config"
                    v-model="ocrForm.local_config_path"
                    type="text"
                    name="ocr_local_config"
                    placeholder="/etc/aethergraph/tesseract.conf"
                    autocomplete="off"
                >

                <p class="note">
                  AetherGraph runs Tesseract as a straight command. For Docker or
                  any other arrangement, use the microservice and configure it
                  there.
                </p>
              </template>

              <template v-else>
                <label>Priority servers</label>
                <div class="ocr-servers">
                  <div class="ocr-server-row">
                    <span class="server-label">1st</span>
                    <span class="status-dot" :class="settingsStatus.ocr_server_1_status" :title="statusLabel(settingsStatus.ocr_server_1_status)"></span>
                    <input
                        v-model="ocrForm.server_1_host"
                        type="text"
                        placeholder="hostname or IP"
                        class="host-input"
                        autocomplete="off"
                    >
                    <span class="port-sep">:</span>
                    <input
                        v-model="ocrForm.server_1_port"
                        type="number"
                        placeholder="3000"
                        class="port-input"
                        min="1"
                        max="65535"
                    >
                  </div>
                  <div class="ocr-server-row">
                    <span class="server-label">2nd</span>
                    <span class="status-dot" :class="settingsStatus.ocr_server_2_status" :title="statusLabel(settingsStatus.ocr_server_2_status)"></span>
                    <input
                        v-model="ocrForm.server_2_host"
                        type="text"
                        placeholder="hostname or IP"
                        class="host-input"
                        autocomplete="off"
                    >
                    <span class="port-sep">:</span>
                    <input
                        v-model="ocrForm.server_2_port"
                        type="number"
                        placeholder="3000"
                        class="port-input"
                        min="1"
                        max="65535"
                    >
                  </div>
                </div>

                <p class="note">
                  The second server is used only while the first is unreachable.
                  Whether the microservice runs Tesseract natively or in Docker
                  is set in its own config file, not here.
                </p>
              </template>
            </div>
          </section>

          <section class="settings-card">
            <h3>PDF rendering</h3>

            <div class="field-stack">
              <p class="status-line" :class="pdfAvailable ? 'status-ok' : 'status-bad'">
                {{ pdfStatusText }}
              </p>

              <label>Render backend</label>
              <div class="radio-stack">
                <label class="radio-label">
                  <input type="radio" v-model="pdfForm.backend" value="hayro">
                  Hayro — pure Rust, nothing to install
                  <small>Works everywhere, including macOS. It cannot take a PDF's own text layer.</small>
                </label>
                <label class="radio-label">
                  <input type="radio" v-model="pdfForm.backend" value="pdfium">
                  PDFium — needs its shared library
                  <small>The only backend that can take a PDF's own text layer instead of recognising it. macOS will not load its library.</small>
                </label>
                <label class="radio-label is-disabled">
                  <input type="radio" v-model="pdfForm.backend" value="microservice" disabled>
                  Microservice — reserved, not implemented yet
                </label>
              </div>

              <label for="pdf_library_path" :class="{ 'is-disabled': pdfForm.backend !== 'pdfium' }">
                PDFium library path
                <small v-if="pdfForm.backend === 'pdfium'">Leave blank to look beside the executable, then on the system path. Takes effect when the server restarts.</small>
                <small v-else>Only used by the PDFium backend.</small>
              </label>
              <input
                  id="pdf_library_path"
                  v-model="pdfForm.library_path"
                  type="text"
                  name="pdf_library_path"
                  placeholder="/opt/pdfium/libpdfium.so"
                  autocomplete="off"
                  :disabled="pdfForm.backend !== 'pdfium'"
              >

              <label for="pdf_dpi">
                Default resolution (DPI)
                <small>
                  OCR assumes 320 DPI whatever this is set to, so a lower
                  figure trades a little of Tesseract's font-size accuracy for
                  smaller pages.
                </small>
              </label>
              <input
                  id="pdf_dpi"
                  v-model="pdfForm.default_dpi"
                  type="number"
                  name="pdf_dpi"
                  :min="PDF_DPI_MIN"
                  :max="PDF_DPI_MAX"
                  step="1"
              >

              <label>Default format</label>
              <div class="radio-stack">
                <label class="radio-label">
                  <input type="radio" v-model="pdfForm.default_format" value="png">
                  PNG — lossless, best for OCR
                </label>
                <label class="radio-label">
                  <input type="radio" v-model="pdfForm.default_format" value="jpeg">
                  JPEG — smaller files
                </label>
              </div>

              <label class="radio-label">
                <input type="checkbox" v-model="pdfForm.grayscale">
                Render in grayscale by default
              </label>
            </div>
          </section>

        </div>
      </div>

      <div class="settings-actions">
        <sl-button
            type="submit"
            variant="primary"
            :loading="isSaving"
            :disabled="isSaving"
        >
          Save
        </sl-button>
      </div>
    </form>
  </main>
</template>

<script setup lang="ts">
import {onMounted, onUnmounted, reactive, ref, watch} from 'vue';
import { useHead } from '@unhead/vue';
import type {OcrBackend, OcrLocalAvailability, OcrServerStatus, ServiceStatus, SettingsStatus} from '../types/settings';
import {PDF_DPI_MAX, PDF_DPI_MIN} from '../types';
import type {PdfAvailability, PdfImageFormat, PdfRenderBackend} from '../types';

useHead({
  title: 'Settings',
});

const SETTINGS_ENDPOINT = '/api/settings';

/** Matches `pdf::DEFAULT_DPI` in the backend. */
const DEFAULT_PDF_DPI = 300;

const isLoading = ref(false);
const isSaving = ref(false);
const errorMessage = ref('');
const successMessage = ref('');

const settingsStatus = reactive<SettingsStatus>({
  openai_api_key_set: false,
  perplexity_api_key_set: false,
  ocr_server_1: null,
  ocr_server_2: null,
  ocr_backend: 'microservice',
  ocr_local: {
    command: null,
    config_path: null,
  },
  ocr_server_1_status: 'unconfigured',
  ocr_server_2_status: 'unconfigured',
  pdf: {
    backend: 'hayro',
    library_path: null,
    default_dpi: DEFAULT_PDF_DPI,
    default_format: 'png',
    grayscale: false,
  },
});

const settingsForm = reactive({
  openai_api_key: '',
  perplexity_api_key: '',
});

const pdfForm = reactive({
  backend: 'hayro' as PdfRenderBackend,
  library_path: '',
  default_dpi: String(DEFAULT_PDF_DPI),
  default_format: 'png' as PdfImageFormat,
  grayscale: false,
});

const pdfAvailable = ref(false);
const pdfStatusText = ref('Checking for the PDFium library…');

const ocrForm = reactive({
  server_1_host: '',
  server_1_port: '',
  server_2_host: '',
  server_2_port: '',
  backend: 'microservice' as OcrBackend,
  local_command: '',
  local_config_path: '',
});

const ocrLocalAvailable = ref(false);
const ocrLocalStatusText = ref('Checking for Tesseract…');

function applyStatus(status: SettingsStatus): void {
  settingsStatus.openai_api_key_set = status.openai_api_key_set;
  settingsStatus.perplexity_api_key_set = status.perplexity_api_key_set;
  settingsStatus.ocr_server_1 = status.ocr_server_1;
  settingsStatus.ocr_server_2 = status.ocr_server_2;
  settingsStatus.ocr_backend = status.ocr_backend;
  settingsStatus.ocr_local = status.ocr_local;
  settingsStatus.ocr_server_1_status = status.ocr_server_1_status;
  settingsStatus.ocr_server_2_status = status.ocr_server_2_status;

  ocrForm.server_1_host = status.ocr_server_1?.host ?? '';
  ocrForm.server_1_port = status.ocr_server_1?.port?.toString() ?? '';
  ocrForm.server_2_host = status.ocr_server_2?.host ?? '';
  ocrForm.server_2_port = status.ocr_server_2?.port?.toString() ?? '';
  ocrForm.backend = status.ocr_backend;
  ocrForm.local_command = status.ocr_local?.command ?? '';
  ocrForm.local_config_path = status.ocr_local?.config_path ?? '';

  settingsStatus.pdf = status.pdf;
  pdfForm.backend = status.pdf.backend;
  pdfForm.library_path = status.pdf.library_path ?? '';
  pdfForm.default_dpi = status.pdf.default_dpi.toString();
  pdfForm.default_format = status.pdf.default_format;
  pdfForm.grayscale = status.pdf.grayscale;
}

/// Report whether the saved renderer can actually run, so a PDFium install
/// that never happened is visible here rather than only when importing.
///
/// This reflects the *saved* setting, not the radio button above it: the server
/// is asked about the backend it is configured with, so switching the radio
/// without saving does not change what this line says.
async function checkPdfAvailability(): Promise<void> {
  try {
    const response = await fetch('/api/pdf/availability');
    if (!response.ok) {
      pdfAvailable.value = false;
      pdfStatusText.value = 'Could not check the PDF renderer.';
      return;
    }
    const data = await response.json() as PdfAvailability;
    pdfAvailable.value = data.available;
    if (!data.available) {
      pdfStatusText.value = data.error ?? 'PDF import is unavailable.';
      return;
    }
    // Hayro has no library to name, so say what it can and cannot do instead.
    pdfStatusText.value = data.library
        ? `${data.library} loaded. PDF import is available, text layer included.`
        : 'Hayro is rendering. PDF import is available; taking a PDF\'s own text layer is not.';
  } catch (error) {
    console.error(error);
    pdfAvailable.value = false;
    pdfStatusText.value = 'Could not check the PDF renderer.';
  }
}

/// Same idea for the local binary: prove it runs before a scan depends on it.
async function checkOcrLocalAvailability(): Promise<void> {
  ocrLocalStatusText.value = 'Checking for Tesseract…';
  try {
    const response = await fetch('/api/ocr/local/availability');
    if (!response.ok) {
      ocrLocalAvailable.value = false;
      ocrLocalStatusText.value = 'Could not check for Tesseract.';
      return;
    }
    const data = await response.json() as OcrLocalAvailability;
    ocrLocalAvailable.value = data.available;

    if (!data.available) {
      ocrLocalStatusText.value = data.error ?? 'Tesseract is unavailable.';
      return;
    }

    const version = data.version ?? data.command;
    ocrLocalStatusText.value = data.languages.length > 0
        ? `${version} — ${data.languages.join(', ')}`
        : `${version} — no languages installed.`;
  } catch (error) {
    console.error(error);
    ocrLocalAvailable.value = false;
    ocrLocalStatusText.value = 'Could not check for Tesseract.';
  }
}

function statusLabel(s: OcrServerStatus): string {
  return s === 'online' ? 'Online' : s === 'offline' ? 'Offline' : 'Not configured';
}

async function fetchServiceStatus(): Promise<void> {
  try {
    const resp = await fetch(`/api/settings/service/status`);
    if (resp.ok) {
      const data = await resp.json() as ServiceStatus;
      settingsStatus.ocr_server_1_status = data.server_1;
      settingsStatus.ocr_server_2_status = data.server_2;
    }
  } catch (e) {
    console.error('Failed to fetch hOCR status:', e);
  }
}

async function loadSettingsStatus(): Promise<void> {
  isLoading.value = true;
  errorMessage.value = '';

  try {
    const response = await fetch(SETTINGS_ENDPOINT, { headers: { Accept: 'application/json' } });
    if (!response.ok) throw new Error(`${response.status}`);
    applyStatus(await response.json() as SettingsStatus);
  } catch (error) {
    console.error(error);
    errorMessage.value = 'Could not load settings.';
  } finally {
    isLoading.value = false;
  }
}

async function saveSettings(): Promise<void> {
  isSaving.value = true;
  errorMessage.value = '';
  successMessage.value = '';

  const s1Host = ocrForm.server_1_host.trim();
  const s2Host = ocrForm.server_2_host.trim();

  const body = {
    openai_api_key: settingsForm.openai_api_key,
    perplexity_api_key: settingsForm.perplexity_api_key,
    ocr: {
      server_1: s1Host ? { host: s1Host, port: parseInt(ocrForm.server_1_port) || 3000 } : null,
      server_2: s2Host ? { host: s2Host, port: parseInt(ocrForm.server_2_port) || 3000 } : null,
      backend: ocrForm.backend,
      local: {
        command: ocrForm.local_command.trim() || null,
        config_path: ocrForm.local_config_path.trim() || null,
      },
    },
    pdf: {
      backend: pdfForm.backend,
      library_path: pdfForm.library_path.trim() || null,
      default_dpi: parseInt(pdfForm.default_dpi, 10) || DEFAULT_PDF_DPI,
      default_format: pdfForm.default_format,
      grayscale: pdfForm.grayscale,
    },
  };

  try {
    const response = await fetch(SETTINGS_ENDPOINT, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify(body),
    });
    if (!response.ok) throw new Error(`${response.status}`);

    applyStatus(await response.json() as SettingsStatus);
    settingsForm.openai_api_key = '';
    settingsForm.perplexity_api_key = '';
    successMessage.value = 'Settings saved.';
    // Either path may have changed what is actually runnable.
    void checkPdfAvailability();
    if (ocrForm.backend === 'local') void checkOcrLocalAvailability();
  } catch (error) {
    console.error(error);
    errorMessage.value = 'Could not save settings.';
  } finally {
    isSaving.value = false;
  }
}

let fetchServiceInterval: ReturnType<typeof setInterval> | null = null;

function stopServicePolling(): void {
  if (fetchServiceInterval !== null) {
    clearInterval(fetchServiceInterval);
    fetchServiceInterval = null;
  }
}

/// Poll the servers only while they are the backend in use. In local mode the
/// dots are not even shown, so a request a second would buy nothing.
function syncServicePolling(): void {
  if (ocrForm.backend !== 'microservice') {
    stopServicePolling();
    return;
  }
  if (fetchServiceInterval !== null) return;

  void fetchServiceStatus();
  fetchServiceInterval = setInterval(() => {
    void fetchServiceStatus();
  }, 1_000);
}

watch(() => ocrForm.backend, (backend) => {
  syncServicePolling();
  // Probing costs a process spawn, so only when the user is looking at it.
  if (backend === 'local') void checkOcrLocalAvailability();
});

onMounted(() => {
  void loadSettingsStatus();
  void checkPdfAvailability();
  syncServicePolling();
});

onUnmounted(() => {
  stopServicePolling();
});

</script>

<style scoped>
/* Projects.vue's 80rem measure, but keeping the self-scroll this page needs:
   the app shell is `overflow: hidden` at a fixed height, so anything past the
   fold — the Save button included — is otherwise unreachable. */
.settings-layout {
  box-sizing: border-box;
  width: 100%;
  max-width: 80rem;
  margin: 2rem auto;
  padding: 0 1rem;

  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
}

/* Cards of at least 26rem, as many per row as fit: two at desktop width,
   three on a very wide screen, one when narrow. No breakpoint to maintain. */
.settings-groups {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(26rem, 1fr));
  gap: 1.5rem;
  align-items: start;
  margin-top: 1rem;
}

/* A column that holds more than one card. */
.settings-stack {
  display: grid;
  gap: 1.5rem;
  align-content: start;
}

.settings-card {
  box-sizing: border-box;
  padding: 1.25rem;
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
}

.settings-card h3 {
  margin: 0 0 1rem;
  padding-bottom: 0.5rem;
  font-size: 1rem;
  border-bottom: 1px solid var(--color-border);
}

.field-stack {
  display: grid;
  gap: 0.75rem;
}

.field-stack label {
  display: grid;
  gap: 0.25rem;
  font-weight: 600;
}

.field-stack small {
  font-weight: 400;
  line-height: 1.4;
  color: var(--color-text-muted);
}

.field-stack code {
  font-size: 0.85em;
  padding: 0 0.15rem;
  background: var(--color-bg-muted);
  border-radius: 0.2rem;
}

.field-stack input[type="text"],
.field-stack input[type="number"],
.host-input,
.port-input {
  box-sizing: border-box;
  padding: 0.5rem 0.625rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font: inherit;
}

.settings-actions {
  margin: 1.5rem 0 1rem;
}

/* OCR server rows */
.ocr-servers {
  display: grid;
  gap: 0.5rem;
}

.ocr-server-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.server-label {
  font-weight: 600;
  min-width: 2rem;
  color: var(--color-text-muted);
  font-size: 0.875rem;
}

.host-input {
  flex: 1;
  min-width: 0;
}

.port-sep {
  color: var(--color-text-muted);
}

.port-input {
  width: 5rem;
  flex: 0 0 auto;
}

/* Status dot */
.status-dot {
  display: inline-block;
  width: 0.625rem;
  height: 0.625rem;
  border-radius: 50%;
  flex-shrink: 0;
}
.status-dot.online      { background: #16a34a; }
.status-dot.offline     { background: #dc2626; }
.status-dot.unconfigured { background: #9ca3af; }

/* Radios stack rather than sit in a row: the labels carry explanations now,
   and two long labels side by side wrap badly in a 26rem card. */
.radio-stack {
  display: grid;
  gap: 0.375rem;
}

.field-stack label.radio-label,
.radio-label {
  display: flex;
  align-items: center;
  gap: 0.375rem;
  font-weight: 400;
  cursor: pointer;
}

.radio-label.is-disabled {
  opacity: 0.6;
}

/* Availability lines, for PDFium and for the local Tesseract. */
.status-line {
  margin: 0;
  font-size: 0.85rem;
  white-space: pre-wrap;
}

.status-ok {
  color: var(--color-success, #2d7a44);
}

.status-bad {
  color: #dc2626;
}

.note {
  margin: 0;
  font-size: 0.8rem;
  line-height: 1.4;
  color: var(--color-text-muted);
}

.muted {
  color: var(--color-text-muted);
}

.error-message {
  color: #dc2626;
}

.success-message {
  color: #16a34a;
}
</style>
