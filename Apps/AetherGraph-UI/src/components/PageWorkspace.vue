<template>
  <div class="three-column-grid">

    <!-- Left sidebar -->
    <div class="workspace-left-sidebar"
         :class="{ 'sidebar-collapsed': !isLeftSidebarVisible }">

      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('page-list')">Pages ({{ pages.length }})</div>

        <!-- Selection info -->
        <template v-if="selectionInfo">
          <div class="sidebar-lead-info">{{ selectionInfo.firstName }}-{{ selectionInfo.lastName }}</div>
        </template>
        <div style="flex: 0"></div>

        <sl-icon-button
            name="check-all"
            label="Select all"
            :disabled="!pages.length"
            @click="selectAll"
        ></sl-icon-button>

        <sl-icon-button
            name="x-lg"
            label="Select none"
            :disabled="!pages.length"
            @click="selectNone"
        ></sl-icon-button>

        <sl-icon-button
            name="book-half"
            label="Show even pages"
            @click="onFilterChange(filterMode === 'even' ? 'all' : 'even')"
            :disabled="!canPagesBeFiltered"
            :class="{ 'filter-button-active': effectiveFilterMode === 'even' }"
        ></sl-icon-button>

        <sl-icon-button
            name="book-half"
            label="Show odd pages"
            @click="onFilterChange(filterMode === 'odd' ? 'all' : 'odd')"
            :disabled="!canPagesBeFiltered"
            class="icon-flipped"
            :class="{ 'filter-button-active': effectiveFilterMode === 'odd' }"
        ></sl-icon-button>
      </div>

      <div
          class="workspace-page-list-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('page-list') }"
      >
        <PageList
            ref="pageListComponentRef"
            :pages="pages"
            :selected-page-indices="selectedPageSet"
            :current-page-index="currentPageIndex"
            :is-page-in-filter="isInFilter"
            :columns="pageListColumns"
            :page-extras="pageExtras"
            @navigate="navigatePage"
            @page-click="handleListClick"
        />
      </div>

      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('section-structure')">Sections</div>
        <div style="flex: 1"></div>

        <!-- The only thing that re-reads the structure database: the page
             loads it once, and MCP writes to it from outside the page. Sits in
             the lead, so it is there even with the panel folded shut. -->
        <sl-icon-button
            name="arrow-clockwise"
            label="Reload structure"
            :disabled="structureLoading"
            :class="{ 'icon-spinning': structureLoading }"
            @click="loadStructureDb()"
        ></sl-icon-button>
      </div>
      <div
          class="workspace-structure-outline-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('section-structure') }"
      >
        <StructureOutline :structure="structure" :pages="pages" @navigate="goToHeadline"/>
      </div>

      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('work-items')">
          Work ({{ workItemsPanelRef?.count ?? 0 }})
        </div>
        <div style="flex: 0"></div>

        <!-- Stepping through the pages with work on them is the point of the
             panel, so the arrows sit in the lead, where they are still
             reachable with the sidebar folded shut. -->
        <sl-icon-button
            name="chevron-left"
            label="Previous page with work"
            :disabled="!workItemsPanelRef?.hasPrev"
            @click="workItemsPanelRef?.step(-1)"
        ></sl-icon-button>
        <sl-icon-button
            name="chevron-right"
            label="Next page with work"
            :disabled="!workItemsPanelRef?.hasNext"
            @click="workItemsPanelRef?.step(1)"
        ></sl-icon-button>
      </div>
      <div
          class="workspace-work-items-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('work-items') }"
      >
        <WorkItemsPanel
            ref="workItemsPanelRef"
            :machine-name="machineName"
            :pages="pages"
            :current-page-index="currentPageIndex"
            @navigate="setAnchor"
        />
      </div>
    </div>

    <!-- Central: workspace panes -->
    <div class="workspace-workarea">
      <div
          class="workspace-page-strips-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('page-strips') }"
          :ref="setStripWorkareaRef"
      >
        <slot
            name="page-strips"
            :pages="pages"
            :filtered-pages="filteredPages"
            :visible-pages="visiblePages"
            :selected-page-indices="selectedPageSet"
            :current-page-index="currentPageIndex"
            :current-page="currentPage"
            :current-page-crop="currentPageCrop"
            :focus-page="focusPage"
            :set-anchor="setAnchor"
            :extend-selection="extendSelection"
            :thumb-base-url="thumbBaseUrl"
            :scan-base-url="scanBaseUrl"
            :show-page-strips="!isPanelVisible('page-strips')"
            :show-page-canvas="!isPanelVisible('page-canvas')"
            :hocr-page="hocrContext.hocrPage.value"
            :palette="effectivePalette"
        >
          <div class="strip-grid">
            <PageStrip
                v-for="page in visiblePages"
                :key="page.index"
                :data-page-idx="page.index"
                :page="page"
                :edge="stripEdge ?? 'all'"
                :thumbBaseUrl="thumbBaseUrl"
                :fraction="stripFraction ?? 1"
                :showOverlay="showCropOverlay ?? false"
                :crop="pageCrops?.get(page.index) ?? page.crop_edges"
                :palette="effectivePalette"
                :selected="selectedPageSet.has(page.index)"
                :machine-name="machineName"
                :is-current="page.index === currentPageIndex"
                :hocr-sync-data="page.index === currentPageIndex ? hocrContext.hocrPage.value : null"
                :flows="flowsMap"
                :layouts="layoutsMap"
                :show-layers="showLayers"
                :show-blocks="showBlocks"
                :show-hints="showHints"
                @click="handleStripClick(page.index, $event)"
            />
          </div>
        </slot>
      </div>

      <div
          class="workspace-page-canvas-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('page-canvas') }"
      >
        <slot
            name="page-canvas"
            :pages="pages"
            :filtered-pages="filteredPages"
            :visible-pages="visiblePages"
            :selected-page-indices="selectedPageSet"
            :current-page-index="currentPageIndex"
            :current-page="currentPage"
            :current-page-crop="currentPageCrop"
            :focus-page="focusPage"
            :set-anchor="setAnchor"
            :extend-selection="extendSelection"
            :thumb-base-url="thumbBaseUrl"
            :scan-base-url="scanBaseUrl"
            :show-page-strips="!isPanelVisible('page-strips')"
            :show-page-canvas="!isPanelVisible('page-canvas')"
            :palette="effectivePalette"
            :pointer-settings="pointerSettings"
            :dim-layers="dimLayers"
        >
          <PageCanvas
              v-if="currentPage && currentPageCrop"
              :page="currentPage"
              :image-base-url="scanBaseUrl"
              :crop="currentPageCrop"
              :show-crop-overlay="showCropOverlay ?? false"
              :palette="effectivePalette"
              :hocr-level="hocrLevel"
              :pointer-settings="pointerSettings"
              :interaction-update="pageInteractionUpdate"
              :interaction-click="pageInteractionClick"
              :interaction-drag="pageInteractionDrag"
              :flows="flowsMap"
              :layouts="layoutsMap"
              :carea-layers="showLayers"
              :machine-name="machineName"
              :dim-layers="dimLayers"
          />
        </slot>
      </div>
    </div>

    <!-- Right sidebar -->
    <div class="workspace-right-sidebar"
         :class="{ 'sidebar-collapsed': !isRightSidebarVisible }">

      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('tools')">Tools</div>
      </div>

      <div class="workspace-tools"
           :class="{ 'workspace-pane-hidden': !isPanelVisible('tools') }">

        <div class="sidebar-content">

          <!-- Tools -->

          <slot
              name="tools"
              :pages="pages"
              :filtered-pages="filteredPages"
              :visible-pages="visiblePages"
              :selected-pages="selectedPages"
              :selection-info="selectionInfo"
              :current-page-index="currentPageIndex"
              :current-page="currentPage"
              :focus-page="focusPage"
              :page-db-next-batch="pageDbNextBatch"
              :has-changes="hasChanges"
          />

        </div>
      </div>

      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('ocr-structure')">hOCR</div>
        <div style="flex: 1"></div>
        <sl-icon-button name="chevron-expand"   @click="hocrOutlineRef?.expandAll()"/>
        <sl-icon-button name="chevron-contract" @click="hocrOutlineRef?.collapseAll()"/>
      </div>

      <div
          class="workspace-hocr-outline-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('ocr-structure') }"
      >
        <HocrOutline
            ref="hocrOutlineRef"
            :flows="flows"
            :layouts="layouts"
            :palette="effectivePalette"
            :initial-collapse-mode="hocrInitialCollapseMode"
        />
      </div>
    </div><!-- end workspace-right-sidebar -->

  </div>
</template>

<script setup lang="ts">
import type {Ref, VNodeRef} from 'vue';
import {computed, nextTick, onMounted, onUnmounted, ref, watch, inject} from 'vue';
import {onBeforeRouteLeave, useRoute, useRouter} from 'vue-router';
import {useFilteredPages, makeIsInFilter} from "../composables/useFilteredPages";
import {usePageFilterNavigation} from "../composables/usePageFilterNavigation";
import { useHocrContext } from '../composables/useHocr';
import { isTypingTarget } from '../utils/dom';
import type {
  CropEdges, FlowSchema, HocrLevel,
  LayoutSchema, Page, PageDb, PageInteractionUpdate, PanelId, PointerSettings, StructureDb, EditorPalette,
  Project, DimLayers
} from '../types';
import { DEFAULT_PALETTE } from '../types';
import type {PanelVisibility} from '../types';
import PageStrip from '../components/PageStrip.vue';
import PageCanvas from './PageCanvas.vue';
import PageList from "../components/PageList.vue";
import HocrOutline from "../components/HocrOutline.vue";
import StructureOutline from "../components/StructureOutline.vue";
import WorkItemsPanel from "../components/WorkItemsPanel.vue";

type PageListColumn = "index" | "batch" | "name" | "scan" | "name-or-scan" | "extras";

type PageWorkspaceKeyboardContext = {
  pages: Page[];
  filteredPages: Page[];
  visiblePages: Page[];
  selectionInfo: {
    firstIdx: number;
    lastIdx: number;
    centerIdx: number;
    firstName: string;
    lastName: string;
    centerName: string;
    count: number;
  } | null;
  focusPage: (pageIndex: number) => void;
  navigatePage: (delta: number) => void;
};

type PageWorkspaceKeyboardHandler = (
    event: KeyboardEvent,
    context: PageWorkspaceKeyboardContext,
) => boolean | void;

const props = withDefaults(defineProps<{
      machineName: string;
      projectName: string,
      canPagesBeFiltered?: boolean;
      formatPageExtras?: (pages: Page[]) => Map<number, string>;
      pageListColumns?: PageListColumn[];
      pageCrops?: Map<number, CropEdges>;
      isPageChanged?: (page: Page) => boolean;
      stripEdge?: string;
      stripFraction?: number;
      showCropOverlay?: boolean;
      palette?: EditorPalette | null;
      project?: Project | null;
      hocrLevel?: HocrLevel | null;
      flows?: FlowSchema[];
      layouts?: LayoutSchema[];
      showLayers?: { flow: boolean; layout: boolean };
      showBlocks?: boolean;
      showHints?: boolean;
      pointerSettings?: PointerSettings;
      panels: PanelVisibility | null;
      initialPageStem?: string;
      keyboardHandler?: PageWorkspaceKeyboardHandler;
      pageInteractionUpdate?: PageInteractionUpdate;
      pageInteractionClick?: () => void;
      pageInteractionDrag?: (x1: number, y1: number, x2: number, y2: number) => void;
      isNoHocrAcceptable?: boolean;
      hocrInitialCollapseMode?: 'all' | 'block' | 'carea' | 'none';
      dimLayers?: DimLayers;
    }>(), {
      canPagesBeFiltered: true,
      palette: null,
      project: null,
      isNoHocrAcceptable: true,
      hocrInitialCollapseMode: 'none',
    }
);

const emit = defineEmits<{
  pagesLoaded: [data: PageDb];
  structureLoaded: [data: StructureDb];
  /**
   * A headline row was followed: its page is now current, and this is the
   * block it points at, for a mode that can select one.
   */
  headlineActivate: [target: { page: Page; block_id: string }];
  currentPageChange: [page: Page | null];
}>();

const effectivePalette = computed(() => {
  return { ...DEFAULT_PALETTE, ...(props.palette || props.project?.editor_palette || {}) };
});

const canPagesBeFiltered = computed(() => props.canPagesBeFiltered ?? true);
const pageListColumns = computed(() => props.pageListColumns ?? ["name-or-scan", "extras"]) as Ref<PageListColumn[]>;
const isPanelVisible = (panelId: PanelId) => {
  return props.panels ? props.panels[panelId] : false;
};
const togglePanel = (panelId: PanelId) => {
  if (props.panels) {
    props.panels[panelId] = !props.panels[panelId];
  }
};
const isLeftSidebarVisible = computed(() => {
  return isPanelVisible('page-list') || isPanelVisible('section-structure') || isPanelVisible('work-items');
});

// The work panel owns the queue's filters, so it also owns what "the next page
// with work" means; the lead only borrows its arrows. It stays mounted while
// the pane is folded away, which is what keeps those arrows live.
const workItemsPanelRef = ref<InstanceType<typeof WorkItemsPanel> | null>(null);
const isRightSidebarVisible = computed(() => {
  return isPanelVisible('tools') || isPanelVisible('ocr-structure');
});

// ── Mode / tool / edge ───────────────────────────────────────────────
const filterMode = ref('all')
const effectiveFilterMode = computed(() => canPagesBeFiltered.value ? filterMode.value : 'all');

// ── Pages & crop data ────────────────────────────────────────────────
const pages = ref<Page[]>([]);
let pageDbNextBatch = 0;
const structure = ref<StructureDb>({ sections: [], headlines: [] });
/** True while `loadStructureDb` runs, so the reload button can show its work. */
const structureLoading = ref(false);

const thumbBaseUrl = computed(() => `/media/projects/${props.machineName}/pages/thumbs/`);
const scanBaseUrl = computed(() => `/media/projects/${props.machineName}/pages/scans/`);

const flowsMap = computed(() => {
  const map: Record<string, FlowSchema> = {};
  for (const f of props.flows ?? []) {
    map[f.name] = f;
  }
  return map;
});

const layoutsMap = computed(() => {
  const map: Record<string, LayoutSchema> = {};
  for (const l of props.layouts ?? []) {
    map[l.name] = l;
  }
  return map;
});

const currentPage = computed(() => {
  const index = currentPageIndex.value;
  if (index === null) return null;
  return pages.value.find(page => page.index === index) ?? null;
});
const currentPageCrop = computed(() => {
  const page = currentPage.value;
  if (!page) return null;
  return props.pageCrops?.get(page.index) ?? page.crop_edges;
});

// ── hOCR status ──────────────────────────────────────────────────────
const hocrScanned = ref<Set<string>>(new Set());
let hocrStatusInterval: ReturnType<typeof setInterval> | null = null;

async function fetchHocrStatus(): Promise<void> {
  try {
    const resp = await fetch(`/api/projects/${props.machineName}/pages/hocr-status`);
    if (resp.ok) {
      const data = await resp.json() as { scanned: string[] };
      hocrScanned.value = new Set(data.scanned);
    }
  } catch (e) {
    console.error('Failed to fetch hOCR status:', e);
  }
}

const pageExtras = computed(() => {
  if (props.formatPageExtras) {
    return props.formatPageExtras(pages.value);
  }
  const map = new Map<number, string>();
  for (const page of pages.value) {
    if (hocrScanned.value.has(page.scan)) map.set(page.index, 'hOCR');
  }
  return map;
});

// ── Selection ────────────────────────────────────────────────────────
// selectionAnchor = first-clicked page (plain click resets accumulator).
// currentPageIndex = free end of range (also used for zoom focus).

const selectionAnchor = ref<number | null>(null);
const currentPageIndex = ref<number | null>(null);

// selectedPages: ordered slice of pages[] between anchor and current.
const selectedPages = computed(() => {
  const all = pages.value;
  if (!all.length) return [];
  const anchor = selectionAnchor.value;
  const current = currentPageIndex.value;
  if (anchor === null && current === null) return [];
  const anchorPos = anchor !== null ? all.findIndex(p => p.index === anchor) : -1;
  const currentPos = current !== null ? all.findIndex(p => p.index === current) : -1;
  if (anchorPos < 0 && currentPos < 0) return [];
  if (anchorPos < 0) return current !== null ? [all[currentPos]] : [];
  if (currentPos < 0) return [all[anchorPos]];
  const lo = Math.min(anchorPos, currentPos);
  const hi = Math.max(anchorPos, currentPos);
  return all.slice(lo, hi + 1);
});

const isInFilter = makeIsInFilter(effectiveFilterMode);

// filteredPages: selectedPages narrowed to pages that pass the filter.
// ALL edit operations iterate this — pages outside the filter are never touched.
const filteredPages = useFilteredPages(effectiveFilterMode, selectedPages);

// selectedPageSet: set of indices in filteredPages (for highlight/overlay).
const selectedPageSet = computed(() => new Set(filteredPages.value.map(p => p.index)));

// visiblePages: pages shown in the strip grid — only those passing the filter.
const visiblePages = useFilteredPages(effectiveFilterMode, pages);


// ── Selection info (for tools panel) ────────────────────────────────
const selectionInfo = computed(() => {
  const fp = filteredPages.value;
  if (!fp.length) return null;
  const first = fp[0];
  const last = fp[fp.length - 1];
  const center = fp[Math.floor((fp.length - 1) / 2)];
  return {
    firstIdx: first.index,
    lastIdx: last.index,
    centerIdx: center.index,
    firstName: first.name || first.scan,
    lastName: last.name || last.scan,
    centerName: center.name || center.scan,
    count: fp.length,
  };
});


// ── Has changes ──────────────────────────────────────────────────────
const hasChanges = computed(() => {
  return props.isPageChanged
      ? pages.value.some(props.isPageChanged)
      : false;
});

onBeforeRouteLeave(() => {
  if (!hasChanges.value) return true;

  return window.confirm(
      'You have uncommitted changes. Leave this page and discard them?'
  );
});


// ── Refs ─────────────────────────────────────────────────────────────

const pageListComponentRef = ref<InstanceType<typeof PageList> | null>(null);
const hocrOutlineRef = ref<InstanceType<typeof HocrOutline> | null>(null);
const stripWorkareaRef = ref<HTMLElement | null>(null);

const showError = inject<(msg: string) => void>('showError', (msg: string) => {
  console.error('showError fallback:', msg);
});

const setStripWorkareaRef: VNodeRef = el => {
  stripWorkareaRef.value = el instanceof HTMLElement ? el : null;
};

// ── Scroll helpers ───────────────────────────────────────────────────

async function scrollPageListItemIntoView(pageIndex: number) {
  await pageListComponentRef.value?.scrollPageIntoView(pageIndex);
}

async function scrollStripItemIntoView(
    pageIndex: number,
    block: ScrollLogicalPosition = 'nearest',
) {
  await nextTick();
  stripWorkareaRef.value
      ?.querySelector<HTMLElement>(`[data-page-idx="${pageIndex}"]`)
      ?.scrollIntoView({block, inline: 'nearest', behavior: 'smooth'});
}

function focusPage(pageIndex: number) {
  void scrollPageListItemIntoView(pageIndex);
  void scrollStripItemIntoView(pageIndex);
}

// ── Selection actions ────────────────────────────────────────────────
// Plain click: new anchor = apply+reset accumulator.
// click: start new selection and reset adjust-accumulator.

function setAnchor(pageIndex: number) {
  selectionAnchor.value = pageIndex;
  currentPageIndex.value = pageIndex;
  void scrollPageListItemIntoView(pageIndex);
  void scrollStripItemIntoView(pageIndex);
}

// ⇧-click: extend range without resetting accumulator.
function extendSelection(pageIndex: number) {
  currentPageIndex.value = pageIndex;
  void scrollPageListItemIntoView(pageIndex);
  void scrollStripItemIntoView(pageIndex);
}

/**
 * Follow a headline row from the structure outline.
 *
 * The page is this component's business -- it owns the page database and the
 * selection. The block is not: the hOCR of the target page has not even been
 * fetched when this runs, so the id is passed up to the mode, which selects it
 * once the page lands. A mode with no use for a block binds nothing and gets
 * the page change alone.
 */
function goToHeadline(pageIndex: number, blockId: string) {
  // Re-anchoring the page already under the cursor would collapse a multi-page
  // selection for nothing, so only move when the row points elsewhere.
  if (pageIndex !== currentPageIndex.value) setAnchor(pageIndex);
  const page = pages.value.find(p => p.index === pageIndex);
  if (page) emit('headlineActivate', { page, block_id: blockId });
}

function handleListClick(pageIndex: number, e: MouseEvent) {
  (e.shiftKey) ? extendSelection(pageIndex) : setAnchor(pageIndex);
}

function handleStripClick(pageIndex: number, e: MouseEvent) {
  (e.shiftKey) ? extendSelection(pageIndex) : setAnchor(pageIndex);
}

function selectAll() {
  if (pages.value.length) {
    setAnchor(pages.value[0].index);
    extendSelection(pages.value[pages.value.length - 1].index);
    console.log('Select all', filteredPages.value.map(p => p.name || p.scan));
  }
}

function selectNone() {
  selectionAnchor.value = null;
  currentPageIndex.value = null;
  console.log('Select none', filteredPages.value.map(p => p.name || p.scan));
}

const {onFilterChange} = usePageFilterNavigation({
  filterMode,
  pages,
  visiblePages,
  selectionAnchor,
  currentPageIndex,
  setAnchor,
});

// ── Page navigation ──────────────────────────────────────────────────


function navigatePage(delta: number) {
  const navPages = visiblePages.value;
  if (!navPages.length || isTypingTarget(document.activeElement)) return;
  const anchor = selectionAnchor.value ?? navPages[0].index;
  const pos = navPages.findIndex(p => p.index === anchor);
  const next = pos < 0 ? 0 : Math.max(0, Math.min(navPages.length - 1, pos + delta));
  setAnchor(navPages[next].index);
}

// ── Keyboard shortcuts ───────────────────────────────────────────────

function makeKeyboardContext(): PageWorkspaceKeyboardContext {
  return {
    pages: pages.value,
    filteredPages: filteredPages.value,
    visiblePages: visiblePages.value,
    selectionInfo: selectionInfo.value,
    focusPage,
    navigatePage,
  };
}

function onKeyDown(e: KeyboardEvent) {
  if (isTypingTarget(e.target)) return;

  if (props.keyboardHandler?.(e, makeKeyboardContext()) === true) {
    return;
  }

  switch (e.key) {
    case ',':
      e.preventDefault();
      navigatePage(-1);
      return;
    case '.':
      e.preventDefault();
      navigatePage(1);
      return;
    case '<':
      e.preventDefault();
      navigatePage(-10);
      return;
    case '>':
      e.preventDefault();
      navigatePage(10);
      return;
  }
}

function setPageDb(data: PageDb) {
  pages.value = data.pages;
  pageDbNextBatch = data.next_batch;
  emit('pagesLoaded', data);
  if (data.pages.length > 0) {
    let initialIndex = 0;
    if (props.initialPageStem) {
      const found = data.pages.findIndex(p => p.scan.replace(/\.[^.]+$/, '') === props.initialPageStem);
      if (found !== -1) initialIndex = found;
    }
    setAnchor(data.pages[initialIndex].index);
  }
}

function setStructureDb(data: StructureDb) {
  structure.value = data;
  emit('structureLoaded', data);
}

async function loadPageDb(data?: PageDb) {
  if (data) {

  } else {
    try {
      const res = await fetch(`/api/projects/${props.machineName}/pages`);
      if (!res.ok) {
        const text = await res.text();
        showError(text || `Failed to load pages: ${res.statusText}`);
        return;
      }
      const data = (await res.json()) as PageDb;
      setPageDb(data);
    } catch (e) {
      console.error('Failed to load pages:', e);
      showError(e instanceof Error ? e.message : String(e));
    }
  }
}

async function savePageDb(): Promise<void> {
  const pageDb: PageDb = {
    pages: pages.value,
    next_batch: pageDbNextBatch,
  };

  const resp = await fetch(`/api/projects/${props.machineName}/pages`, {
    method: 'PUT',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(pageDb),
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
    const finalMsg = errorMsg || `Failed to save pages: ${resp.statusText}`;
    showError(finalMsg);
    throw new Error(finalMsg);
  }
}

async function loadStructureDb() {
  structureLoading.value = true;
  try {
    const res = await fetch(`/api/projects/${props.machineName}/structure`);
    if (!res.ok) {
      const text = await res.text();
      showError(text || `Failed to load structure: ${res.statusText}`);
      return;
    }
    const data = (await res.json()) as StructureDb;
    setStructureDb(data);
  } catch (e) {
    console.error('Failed to load structure:', e);
    showError(e instanceof Error ? e.message : String(e));
  } finally {
    structureLoading.value = false;
  }
}

async function saveStructureDb(): Promise<void> {
  const resp = await fetch(`/api/projects/${props.machineName}/structure`, {
    method: 'PUT',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(structure.value),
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
    const finalMsg = errorMsg || `Failed to save structure: ${resp.statusText}`;
    showError(finalMsg);
    throw new Error(finalMsg);
  }
}

const router = useRouter();
const route = useRoute();

const hocrContext = useHocrContext();

watch(currentPage, (page) => {
  emit('currentPageChange', page);
  if (page) {
    const stem = page.scan.replace(/\.[^.]+$/, '');
    hocrContext.loadHocr(props.machineName, stem, { isNoHocrAcceptable: props.isNoHocrAcceptable });
  } else {
    hocrContext.clearHocr();
  }

  if (page && route.name) {
    const supportsPage = route.matched.some(m => m.path.includes(':page'));
    if (supportsPage) {
      const stem = page.scan.replace(/\.[^.]+$/, '');
      if (route.params.page !== stem) {
        router.replace({
          name: route.name,
          params: { ...route.params, page: stem }
        });
      }
    }
  }
});

// The strip grid reflows when the crop edge or its percentage changes: strips
// turn into narrow slices, so the row width changes and every page lands
// somewhere else. Pull the current page back into view, centred, so the user
// does not have to hunt for it.
watch(() => [props.stripEdge, props.stripFraction], () => {
  const pageIndex = currentPageIndex.value;
  if (pageIndex === null) return;
  void scrollStripItemIntoView(pageIndex, 'center');
});

watch(() => hocrContext.error.value, (newError) => {
  if (newError) {
    showError(newError);
  }
});

watch(() => route.params.page, (newStem) => {
  if (newStem && pages.value.length > 0) {
    const stem = String(newStem);
    const found = pages.value.findIndex(p => p.scan.replace(/\.[^.]+$/, '') === stem);
    if (found !== -1 && pages.value[found].index !== currentPageIndex.value) {
      setAnchor(pages.value[found].index);
    }
  }
});

onMounted(async () => {
  document.addEventListener('keydown', onKeyDown);
  await Promise.all([
    loadPageDb(),
    loadStructureDb(),
    fetchHocrStatus()
  ]);

  if (pageListColumns.value.includes('extras')) {
    hocrStatusInterval = setInterval(() => {
      void fetchHocrStatus();
    }, 30_000);
  }
});

onUnmounted(() => {
  document.removeEventListener('keydown', onKeyDown);
  if (hocrStatusInterval !== null) clearInterval(hocrStatusInterval);
});

defineExpose({
  setPageDb,
  savePageDb,
  setStructureDb,
  loadStructureDb,
  saveStructureDb,
  fetchHocrStatus,
  showError
});

</script>

<style>

.three-column-grid {
  flex: 1 1 auto;
  min-height: 0;
  height: 100%;
  display: flex;
  overflow: hidden;
}

/* Left sidebar — vertical flex column */
.workspace-left-sidebar {
  flex: 0 0 14rem;
  min-height: 0;
  max-height: 100%;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--color-border, #dee2e6);
}

/* Left sidebar — content items */

.workspace-page-list-pane {
  flex: 2 1 0;
  min-height: 0;
  overflow-y: auto;
}

.workspace-structure-outline-pane {
  flex: 1 1 0;
  min-height: 0;
  overflow-y: auto;
  border-top: 1px solid var(--color-border, #dee2e6);
}

.workspace-work-items-pane {
  flex: 1 1 0;
  min-height: 0;
  overflow-y: auto;
}

/* Centre */
.workspace-workarea {
  flex: 1 1 auto;
  border-right: 1px solid var(--color-border, #dee2e6);
}

/* Right sidebar — vertical flex column */
.workspace-right-sidebar {
  flex: 0 0 20rem;
  min-height: 0;
  max-height: 100%;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

/* Right sidebar — content items */

.workspace-tools {
  flex: 3 1 0;
  min-height: 0;
  max-height: 100%;
  overflow-y: auto;
  padding: 0;
  border-bottom: 1px solid var(--color-border, #dee2e6);
}

.workspace-hocr-outline-pane {
  flex: 2 1 0;
  min-height: 0;
  max-height: 100%;
  overflow-y: auto;
}

.sidebar-lead {
  font-size: 0.75rem;
  font-weight: 600;
  min-height: 1.2rem;
  color: var(--color-text-muted, #6c757d);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  padding: 0.3rem 0.75rem 0.3rem;
  border-bottom: 1px solid var(--color-border, #dee2e6);
  position: sticky;
  top: 0;
  background: var(--color-surface, #fff);
  z-index: 1;
  display: flex;
  flex-direction: row;
  align-items: center;
  gap: 0.35rem;
}

.sidebar-lead-label {
  writing-mode: horizontal-tb;
  cursor: pointer;
  user-select: none;
}

.sidebar-content {
  padding: 0.75rem;
  font-size: 0.875rem;
  color: var(--color-text-muted, #6c757d);
}

.sidebar-collapsed {
  flex: 0 0 2.4rem;
  display: flex;
  flex-direction: column;
}

.sidebar-collapsed .sidebar-lead {
  position: static;
  min-height: 0;
  min-width: 2.4rem;
  padding: 0.75rem 0;
  align-items: center;
  justify-content: flex-start;
  display: flex;
  flex-direction: column;
}

.sidebar-collapsed .sidebar-lead-label {
  writing-mode: vertical-lr;
  transform: rotate(180deg);
}

.sidebar-collapsed .sidebar-lead-info {
  display: none;
}

.sidebar-lead sl-icon-button::part(base) {
  font-size: 0.9rem;
  padding: 0.1rem;
}

sl-icon-button.filter-button-active::part(base) {
  background: var(--sl-color-primary-200);
  color: var(--sl-color-primary-700);
}

sl-icon-button.filter-button-active:hover::part(base) {
  background: var(--sl-color-primary-300);
}

/* Workarea */

.workspace-workarea {
  min-width: 0;
  min-height: 0;
  max-height: 100%;
  display: flex;
  overflow: hidden;
}

.workspace-page-strips-pane,
.workspace-page-canvas-pane {
  min-width: 0;
  min-height: 0;
  max-height: 100%;
  overflow: hidden;
  transition: flex-basis 160ms ease,
  width 160ms ease,
  border-color 160ms ease;
}

.workspace-page-strips-pane {
  flex: 1 1 45%;
  overflow-y: auto;
}

.workspace-page-canvas-pane {
  flex: 1 1 45%;
  border-left: 1px solid var(--color-border, #dee2e6);
  display: flex;
  min-width: 0;
  min-height: 0;;
}

.workspace-pane-hidden {
  flex: 0 0 0;
  width: 0;
  min-width: 0;
  border-color: transparent;
  overflow: hidden;
}

.strip-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 6px;
  align-content: flex-start;
  user-select: none;
  -webkit-user-select: none;
}


/* Page list */

.page-nav-list li {
  padding: 0.25rem 0.5rem;
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--color-text-muted, #6c757d);
  border-left: 2px solid transparent;
}

.page-nav-list li:hover {
  background: var(--color-bg-muted, #f1f3f5);
}

/* Info panels */
.info-panel {
  border: 1px solid var(--color-border, #dee2e6);
  border-radius: 0.375rem;
  padding: 0.5rem;
  font-size: 0.8rem;
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  margin-bottom: 0.5rem;
}

.info-row {
  display: flex;
  align-items: baseline;
  gap: 0.35rem;
  flex-wrap: wrap;
}

.info-label {
  font-weight: 600;
  color: var(--color-text-muted, #6c757d);
  font-size: 0.7rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  flex-shrink: 0;
}

.info-value {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.info-count {
  color: var(--color-text-muted, #6c757d);
  flex-shrink: 0;
}

.sidebar-lead-info {
  font-weight: 300;
  font-size: 0.7rem;
  color: var(--color-text-muted, #6c757d);
}

.icon-flipped::part(base) {
  transform: scaleX(-1);
}

/* A reload in flight. The button is disabled while it runs, so the turning
   icon is the only sign that the press registered. */
.icon-spinning::part(base) {
  animation: icon-spin 0.8s linear infinite;
}

@keyframes icon-spin {
  to {
    transform: rotate(360deg);
  }
}

</style>
