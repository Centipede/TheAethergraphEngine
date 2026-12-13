<template>
  <PageWorkspace
      ref="workspaceRef"
      :machine-name="machineName"
      :project-name="projectName"
      :initial-page-stem="initialPageStem"
      :panels="panels"
      :page-list-columns="['index', 'batch', 'name', 'scan']"
      :can-pages-be-filtered="false"
  >

    <template #tools="{ currentPageIndex, selectionInfo, selectedPages }">

      <!-- Rename ------------------------------------------------------- -->

      <section class="tool-section">
        <h4 class="tool-section-title">Rename</h4>

        <div class="form-actions">
          <sl-button
              size="small"
              :disabled="selectionInfo === null"
              @click="openForm('rename')"
          >Rename
          </sl-button>
        </div>

        <template v-if="activeForm === 'rename'">
          <form
              class="form-grid"
              @submit.prevent="performRename(selectedPages)"
          >
            <sl-radio-group
                name="scheme"
                label="Scheme"
                help-text="Naming method"
                :value="renameForm.scheme"
                @sl-change="renameForm.scheme = ($event.target as HTMLInputElement).value as RenameScheme"
            >
              <sl-radio-button value="T">Text</sl-radio-button>
              <sl-radio-button value="1">1,2,3,...</sl-radio-button>
              <sl-radio-button value="i">i,ii,iii,iv,...</sl-radio-button>
              <sl-radio-button value="I">I,II,III,IV,...</sl-radio-button>
            </sl-radio-group>

            <sl-input
                name="page_name"
                :placeholder="renamePlaceholder"
                clearable
                :pattern="renamePattern"
                :value="renameForm.pageName"
                @sl-input="renameForm.pageName = ($event.target as HTMLInputElement).value"
            ></sl-input>

            <div class="form-actions">
              <sl-button
                  type="submit"
                  variant="primary"
              >
                Rename pages
              </sl-button>

              <sl-button type="button" @click="closeForm()">
                Cancel
              </sl-button>
            </div>
          </form>
        </template>
      </section>

      <hr class="tool-divider">

      <!-- Append/Insert scans ------------------------------------------ -->

      <section class="tool-section">
        <h4 class="tool-section-title">Append/Insert scans</h4>

        <div class="form-actions">
          <sl-button size="small" @click="openScanForm('append', null)">Append</sl-button>
          <sl-button
              size="small"
              :disabled="currentPageIndex === null"
              @click="openScanForm('insert-before', currentPageIndex)"
          >{{ indexedLabel('Insert before', currentPageIndex) }}
          </sl-button>
          <sl-button
              size="small"
              :disabled="currentPageIndex === null"
              @click="openScanForm('insert-after', currentPageIndex)"
          >{{ indexedLabel('Insert after', currentPageIndex) }}
          </sl-button>
        </div>

        <template v-if="activeForm === 'scans'">
          <form
              ref="uploadFormRef"
              enctype="multipart/form-data"
              class="form-grid"
              @submit.prevent="performUpload"
          >
            <label for="images">
              Image files
              <small>jpg, png, tif, webp</small>
            </label>

            <input
                type="file"
                id="images"
                name="images"
                multiple
                accept=".jpg,.jpeg,.png,.tif,.tiff,.webp"
            >

            <p v-if="uploadError" class="form-error">{{ uploadError }}</p>

            <div class="form-actions">
              <sl-button
                  type="submit"
                  variant="primary"
                  :loading="isUploading"
                  :disabled="isUploading"
              >
                Upload
              </sl-button>

              <sl-button
                  type="button"
                  :disabled="isUploading"
                  @click="cancelUpload"
              >
                Cancel
              </sl-button>
            </div>
          </form>
        </template>
      </section>

      <hr class="tool-divider">

      <!-- Append/Insert from PDF --------------------------------------- -->

      <section class="tool-section">
        <h4 class="tool-section-title">Append/Insert from PDF</h4>

        <div class="form-actions">
          <sl-button
              size="small"
              :disabled="!pdfAvailable"
              @click="openPdfDialog('append', null)"
          >Append
          </sl-button>
          <sl-button
              size="small"
              :disabled="!pdfAvailable || currentPageIndex === null"
              @click="openPdfDialog('insert-before', currentPageIndex)"
          >{{ indexedLabel('Insert before', currentPageIndex) }}
          </sl-button>
          <sl-button
              size="small"
              :disabled="!pdfAvailable || currentPageIndex === null"
              @click="openPdfDialog('insert-after', currentPageIndex)"
          >{{ indexedLabel('Insert after', currentPageIndex) }}
          </sl-button>
        </div>

        <p v-if="!pdfAvailable" class="tool-hint">{{ pdfUnavailableHint }}</p>
      </section>

      <hr class="tool-divider">

      <!-- Remove ------------------------------------------------------- -->

      <section class="tool-section">
        <h4 class="tool-section-title">Remove</h4>

        <div class="form-actions">
          <sl-button
              size="small"
              variant="danger"
              :disabled="selectionInfo === null"
              @click="removePages(selectedPages)"
          >{{ removeLabel(selectionInfo) }}
          </sl-button>
        </div>
      </section>

      <Teleport to="body">
        <PdfImportDialog
            :open="activeForm === 'pdf'"
            :machine-name="machineName"
            :mode="pdfMode"
            :target-page-index="pdfTargetIndex"
            @close="closeForm()"
            @imported="reloadPages()"
        />
      </Teleport>

    </template>

  </PageWorkspace>
</template>

<script setup lang="ts">
import {reactive, ref, onMounted, onUnmounted, computed, inject} from 'vue';
import type {Page} from "../types";
import PageWorkspace from "../components/PageWorkspace.vue";
import PdfImportDialog from "./PdfImportDialog.vue";
import type {PdfAvailability} from "../types";
import { usePanelVisibilityContext } from '../composables/usePanelVisibility';
import { usePersistentPanels } from '../composables/usePersistentPanels';
import { provideHocrContext } from '../composables/useHocr';

const props = defineProps<{
  machineName: string;
  projectName: string;
  initialPageStem?: string;
}>();

provideHocrContext();

const panels = usePersistentPanels('panels.ingestor', {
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

onMounted(() => {
  setActivePanels(panels);
  void checkPdfAvailability();
});
onUnmounted(() => setActivePanels(null));

const workspaceRef = ref<InstanceType<typeof PageWorkspace> | null>(null);

// ── Tool forms ───────────────────────────────────────────────────────
//
// One form at a time. Independent booleans used to let two forms stack in a
// panel that is only a few hundred pixels wide.

type ActiveForm = 'none' | 'rename' | 'scans' | 'pdf';

const activeForm = ref<ActiveForm>('none');

/// Button labels are built here rather than interpolated inline: Vue condenses
/// the whitespace around a `<template v-if>`, which silently turned
/// "Insert before 0" into "Insert before0".
function indexedLabel(prefix: string, index: number | null): string {
  return index === null ? prefix : `${prefix} ${index}`;
}

function removeLabel(selection: { count: number } | null): string {
  if (!selection) return 'Remove';
  return `Remove ${selection.count} page${selection.count === 1 ? '' : 's'}`;
}

function openForm(form: ActiveForm) {
  activeForm.value = form;
}

function closeForm() {
  activeForm.value = 'none';
}

// ── Rename ───────────────────────────────────────────────────────────

type RenameScheme = 'T' | '1' | 'i' | 'I';

type RenameForm = {
  pageName: string;
  scheme: RenameScheme;
}

const renameForm = reactive<RenameForm>({
  pageName: '',
  scheme: '1' as RenameScheme,
});

const renamePattern = computed(() => {
  if(renameForm.scheme === 'T') return '.+';
  else return '[0-9ivxlcdmIVXLCDM]+';
})

const renamePlaceholder = computed(() => {
  if(renameForm.scheme === 'T') return 'E.g.: front, back';
  else if(renameForm.scheme === 'i') return 'E.g.: i, ivmmc';
  else if(renameForm.scheme === 'I') return 'E.g.: II, XIII';
  else return 'E.g.: 1, 13, 100';
})

async function performRename(selectedPages: Page[]): Promise<void> {
  const renamed = rename(selectedPages, renameForm.pageName, renameForm.scheme);

  if (!renamed) {
    return;
  }

  try {
    await workspaceRef.value?.savePageDb();
    closeForm();
  } catch (e) {
    console.error(e);
  }
}

function renameToNumbers(filteredPages: Page[], start: number) {
  if(filteredPages.length === 0) return [];
  const indexOffset = filteredPages[0].index;
  return filteredPages.map(page => page.index - indexOffset + start)
}

function rename(filteredPages: Page[], page_name: string, scheme: 'T' | '1' | 'i' | 'I'): boolean {
  if(filteredPages.length === 0) return false;

  if (scheme === 'i' || scheme === 'I') {
    let start = parseRoman(page_name);

    if (start === null) {
      start = parseInt(page_name, 10);
      if (Number.isNaN(start)) {
        return false;
      }
    }

    const names = renameToNumbers(filteredPages, start);
    for (let i = 0; i < filteredPages.length; i++) {
      const name = toRoman(names[i]);
      filteredPages[i].name = scheme === 'I' ? name.toUpperCase() : name.toLowerCase();
    }
  }
  else if (scheme === '1') {
    const start = parseInt(page_name, 10);

    if (Number.isNaN(start)) {
      return false;
    }

    const names = renameToNumbers(filteredPages, start);
    for (let i = 0; i < filteredPages.length; i++) {
      filteredPages[i].name = names[i].toString();
    }
  }
  else if (scheme === 'T') {
    filteredPages.forEach(page => {page.name = page_name})
  }

  return true;
}

const romanValues: Record<string, number> = {
  I: 1,
  V: 5,
  X: 10,
  L: 50,
  C: 100,
  D: 500,
  M: 1000,
};

const valuesRoman: readonly [number, string][] = [
  [1000, 'M'],
  [900, 'CM'],
  [500, 'D'],
  [400, 'CD'],
  [100, 'C'],
  [90, 'XC'],
  [50, 'L'],
  [40, 'XL'],
  [10, 'X'],
  [9, 'IX'],
  [5, 'V'],
  [4, 'IV'],
  [1, 'I'],
];

function parseRoman(s: string): number | null {
  const upper = s.toUpperCase();

  let total = 0;
  let prev = 0;

  for (let i = upper.length - 1; i >= 0; i--) {
    const ch = upper[i];
    const val = romanValues[ch];

    if (val === undefined) {
      return null;
    }

    total += val < prev ? -val : val;
    prev = val;
  }

  return total > 0 ? total : null;
}


function toRoman(n: number): string {
  let out = '';

  for (const [value, symbol] of valuesRoman) {
    while (n >= value) {
      out += symbol;
      n -= value;
    }
  }

  return out;
}


// ── Append/Insert/Remove ─────────────────────────────────────────────

const uploadFormRef = ref<HTMLFormElement | null>(null);
const isUploading = ref(false);
const uploadError = ref('');
type UploadMode = 'append' | 'insert-before' | 'insert-after';
const uploadMode = ref<UploadMode>('append');
const targetPageIndex = ref<number | null>(null);

function openScanForm(mode: UploadMode, index: number | null) {
  uploadMode.value = mode;
  targetPageIndex.value = index;
  uploadError.value = '';
  openForm('scans');
}

function cancelUpload() {
  uploadMode.value = 'append';
  targetPageIndex.value = null;
  closeForm();
}

async function performUpload(): Promise<void> {
  if (!uploadFormRef.value) return;

  const formData = new FormData(uploadFormRef.value);
  const files = formData.getAll('images');

  if (!files.length || files.every(file => !(file instanceof File) || !file.name)) {
    uploadError.value = 'Choose at least one image file.';
    return;
  }

  isUploading.value = true;
  uploadError.value = '';

  var url = `/api/projects/${props.machineName}/pages/append`;
  if (uploadMode.value === 'insert-before') {
    url = `/api/projects/${props.machineName}/pages/insert?before=${targetPageIndex.value}`;
  }
  if (uploadMode.value === 'insert-after') {
    url = `/api/projects/${props.machineName}/pages/insert?after=${targetPageIndex.value}`;
  }

  try {
    const resp = await fetch(url, {
      method: 'POST',
      body: formData,
    });

    if (!resp.ok) {
      const text = await resp.text();
      let errorMsg = text;
      try {
        const json = JSON.parse(text);
        if (json.error) errorMsg = json.error;
      } catch (e) {
        // Not JSON
      }
      const finalMsg = errorMsg || `Upload failed: ${resp.statusText}`;
      uploadError.value = finalMsg;
      showError?.(finalMsg);
      return;
    }

    uploadFormRef.value.reset();
    closeForm();

    resp.json().then(data => {
      workspaceRef.value?.setPageDb(data);
    })

  } catch (e) {
    console.error(e);
    uploadError.value = 'Network error.';
  } finally {
    isUploading.value = false;
  }
}

// ── PDF import ───────────────────────────────────────────────────────

const pdfMode = ref<UploadMode>('append');
const pdfTargetIndex = ref<number | null>(null);
const pdfAvailable = ref(false);
const pdfUnavailableHint = ref('Checking whether PDF import is available…');

function openPdfDialog(mode: UploadMode, index: number | null) {
  pdfMode.value = mode;
  pdfTargetIndex.value = index;
  openForm('pdf');
}

/// Decide up front whether the PDF buttons can do anything, so a missing
/// libpdfium shows as a disabled section with a reason rather than an error
/// on first click.
async function checkPdfAvailability(): Promise<void> {
  try {
    const resp = await fetch('/api/pdf/availability');
    if (!resp.ok) {
      pdfAvailable.value = false;
      pdfUnavailableHint.value = 'PDF import is unavailable.';
      return;
    }
    const data = await resp.json() as PdfAvailability;
    pdfAvailable.value = data.available;
    pdfUnavailableHint.value = data.error ?? 'PDF import is unavailable.';
  } catch (e) {
    console.error(e);
    pdfAvailable.value = false;
    pdfUnavailableHint.value = 'PDF import is unavailable.';
  }
}

/// Pull the page list back from the server after an import changed it.
async function reloadPages(): Promise<void> {
  try {
    const resp = await fetch(`/api/projects/${props.machineName}/pages`);
    if (resp.ok) {
      workspaceRef.value?.setPageDb(await resp.json());
    }
  } catch (e) {
    console.error(e);
  }
}

async function removePages(pages: Page[]) {
  if (!pages.length) return;
  if (!window.confirm(`Remove ${pages.length} page(s)?`)) return;

  const pageIndices = pages.map(p => p.index);
  const url = `/api/projects/${props.machineName}/pages/remove`;
  try {
    const resp = await fetch(url, {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({indices: pageIndices}),
    })

    if (!resp.ok) {
      const text = await resp.text();
      let errorMsg = text;
      try {
        const json = JSON.parse(text);
        if (json.error) errorMsg = json.error;
      } catch (e) {
        // Not JSON
      }
      const finalMsg = errorMsg || `Failed to remove pages: ${resp.statusText}`;
      console.error(finalMsg);
      showError?.(finalMsg);
      return;
    }

    resp.json().then(data => {
      workspaceRef.value?.setPageDb(data);
    })
  }
  catch(e) {
    console.error(e)
  }
}

</script>

<style scoped>

/* The tools panel is a narrow sidebar, so the buttons are grouped into
   titled sections rather than one long row. `.form-actions` had no rule of
   its own here, which is why the buttons used to run together. */

.tool-section {
  display: grid;
  gap: 0.375rem;
}

.tool-section-title {
  margin: 0;
  font-size: 0.75rem;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--color-text-muted);
}

.tool-divider {
  margin: 0.75rem 0;
  border: 0;
  border-top: 1px solid var(--color-border, #dee2e6);
}

.form-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.375rem;
  align-items: center;
}

.tool-hint {
  margin: 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}
.form-grid {
  border: 1px solid var(--color-border, #dee2e6);
  border-radius: 0.375rem;
  padding: 0.5rem;
  font-size: 0.8rem;
  margin-bottom: 0.5rem;

  display: grid;
  gap: 0.75rem;
}

.form-grid h3 {
  margin: 1rem 0 0;
  font-size: 1rem;
}

.form-grid label {
  display: grid;
  gap: 0.25rem;
  font-weight: 600;
}

.form-grid small {
  font-weight: 400;
  color: var(--color-text-muted);
}

.form-grid input[type="text"],
.form-grid input[type="number"] {
  padding: 0.5rem 0.625rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font: inherit;
}
</style>
