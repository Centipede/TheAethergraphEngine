<template>
  <div class="page-canvas" :class="{ 'page-canvas--hide-toolbars': !showToolInfoBars, 'page-canvas--all-evidence': showAllEvidence }">
    <div class="page-canvas-toolbar" v-if="!presentationOnly">
      <sl-checkbox size="small" :checked="showConfidence" @sl-change="showConfidence = $event.target.checked">Confidence</sl-checkbox>
      <sl-checkbox size="small" :checked="applyProcessing" @sl-change="applyProcessing = $event.target.checked">Processing</sl-checkbox>
    </div>

    <div
        class="interactive-area"
        :class="[pointerVisible ? 'cursor-mode-off' : '', presentationOnly ? 'interactive-area--presentation-only' : '']"
        @mousemove="updatePointerAction"
        @mouseenter="changePointerState(true)"
        @mouseleave="changePointerState(false)"
        @mousedown="handleMouseDown"
        @mouseup="handleMouseUp"
        @click="performPendingAction"
    >
      <!-- page / overlays / workspace content -->
      <div
          ref="imageFrameRef"
          class="page-canvas-image-frame"
      >
        <div
            ref="imageWrapRef"
            class="page-canvas-image-wrap"
            :style="imageWrapStyle"
        >
          <img id="scan-image"
               :src="src"
               class="page-canvas-image"
               :style="imageStyle"
               :alt="label"
               :title="label"
               draggable="false"
               @dragstart.prevent
          />

          <template v-if="showCropOverlay && crop">
            <div class="preview-discard" :style="topDiscardStyle"/>
            <div class="preview-discard" :style="bottomDiscardStyle"/>
            <div class="preview-discard" :style="leftDiscardStyle"/>
            <div class="preview-discard" :style="rightDiscardStyle"/>
            <div class="preview-crop-area" :style="cropAreaStyle"/>
          </template>

          <div v-for="item in overlayItems"
               :key="item.id"
               class="hocr-overlay"
               :class="[`hocr-overlay--${item.role}`, { 'hocr-overlay--selected': isItemSelected(item.id), 'hocr-overlay--indicated': item.id === indicatedItemId }]"
               :style="overlayItemStyle(item)"
          >
            <div v-if="isDimmed(item)"
                 class="hocr-dimmed-overlay" />

            <div class="hocr-overlay-item-info"
                 v-if="showBadges && item.role === 'active'">
              <span class="hocr-overlay-item-kind"
                    v-if="item.kind">{{ item.kind }}</span>
              <span class="hocr-overlay-item-lang" v-if="item.lang">[{{ item.lang }}]</span>
              <span class="hocr-overlay-item-index">#{{ item.index }}</span>
              <span class="hocr-overlay-item-wconf" v-if="item.wconf != null">{{ item.wconf }}%</span>
              <span class="hocr-overlay-item-id">{{ item.id }}</span>
            </div>

            <!-- BLOCK HINTS (break/continue paragraph) -->

            <div v-if="showBlockHints && item.level === 'block' && item.hints && !isDimmed(item)"
                 class="hocr-block-hints">

              <!-- One marker per edge, always on. Every outcome -- break,
                   continue, a quarrel with the neighbour, a block that
                   contradicts itself, or no decision -- is a value of the same
                   verdict, so it is one icon rather than a stack of them. -->
              <div v-for="edge in (['preceding', 'following'] as const)"
                   :key="edge"
                   v-show="verdictFor(item.hints, edge)"
                   class="hocr-block-evidence"
                   :class="[`hocr-block-evidence--${edge}`, verdictClass(item.hints, edge)]">
                <EvidenceIcon
                    v-if="verdictFor(item.hints, edge)"
                    kind="verdict"
                    :verdict="verdictFor(item.hints, edge)!"
                    :evidence="verdictEvidence(item.hints, edge)"
                    :size="18"
                />
              </div>

              <!-- The reasoning behind those verdicts. Hidden until the block
                   is hovered or selected (see the CSS below), because showing
                   it for every block at once buries the page. -->
              <div class="hocr-block-evidence-group">
                <div class="hocr-block-hints-container hocr-block-hints-container--top">
                  <div v-for="t in precedingTests"
                       :key="t.key"
                       v-show="hasEvidence(item.hints[t.key])"
                       class="hocr-block-evidence"
                       :class="getEvidenceClass(item.hints[t.key]!)">
                    <EvidenceIcon :kind="t.kind" :evidence="item.hints[t.key]" />
                  </div>
                </div>

                <div class="hocr-block-hints-container hocr-block-hints-container--bottom">
                  <div v-for="t in followingTests"
                       :key="t.key"
                       v-show="hasEvidence(item.hints[t.key])"
                       class="hocr-block-evidence"
                       :class="getEvidenceClass(item.hints[t.key]!)">
                    <EvidenceIcon :kind="t.kind" :evidence="item.hints[t.key]" />
                  </div>
                </div>

                <div v-if="hasEvidence(item.hints.test_x_indent) && item.firstWordBbox"
                     class="hocr-block-evidence hocr-block-evidence--indent"
                     :class="getEvidenceClass(item.hints.test_x_indent!)"
                     :style="overlayItemAlignWithWord(item, item.firstWordBbox, 'indent')">
                  <EvidenceIcon kind="x_indent" :evidence="item.hints.test_x_indent" />
                </div>
                <div v-if="hasEvidence(item.hints.test_x_dedent) && item.lastWordBbox"
                     class="hocr-block-evidence hocr-block-evidence--dedent"
                     :class="getEvidenceClass(item.hints.test_x_dedent!)"
                     :style="overlayItemAlignWithWord(item, item.lastWordBbox, 'dedent')">
                  <EvidenceIcon kind="x_dedent" :evidence="item.hints.test_x_dedent" />
                </div>
              </div>
            </div>
          </div>

          <!-- PAGE HINTS (dropcap, image, garbage, ...) -->

          <template v-if="page.hints">
            <div v-for="(hint, index) in page.hints"
                 :key="index"
                 class="hint-overlay"
                 :class="`hint-overlay--${hint.type}`"
                 :style="hintStyle(hint)"
            />
          </template>

          <div v-if="isDragging && dragRectStyle" class="drag-rect" :style="dragRectStyle" />
        </div>

      </div>

      <CustomPointer
          v-if="!presentationOnly"
          :visible="pointerVisible"
          :enabled="pointerSettings?.enabled ?? true"
          :x="pointerX"
          :y="pointerY"
          :color="pointerSettings?.color ?? '#000000'"
          :icon="pointerSettings?.icon ?? ''"
          :label="pointerSettings?.label ?? ''"
      />
    </div>

    <div class="page-canvas-info" v-if="!presentationOnly">
      <span class="page-canvas-hint">(Index: {{ page.index }})</span>
      <span :class="{ 'page-canvas-unnamed': !page.name }">p. {{ label }}</span>
      <span class="page-canvas-hint">(Scan: {{ page.scan }})</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import {computed, inject, ref, type Ref} from 'vue';
import { useHocrContext } from '../composables/useHocr';
import { cropEdgesToRect } from '../utils/geometry';
import {
  type CropEdges,
  type PixelRect,
  findItem,
  getChildren,
  getParentLevel,
  bboxContainsPoint,
  type HocrBbox,
  type HocrLevel,
  type HocrPage,
  type OverlayItem,
  type Evidence,
  type HocrBlockHints,
  type OverlayRole,
  type Page,
  type Hint,
  type PageInteractionUpdate,
  type PointerSettings, type HocrCarea, type HocrBlock, type HocrLine, type HocrWord, findSiblingsAroundCursor,
  type HocrNode,
  type FlowSchema,
  type LayoutSchema,
  type EditorPalette, type HintType, type PageInteractionClick, type PageInteractionDrag,
  type DimLayers,
  type ZoomRequest,
} from '../types';
import { DEFAULT_PALETTE } from '../types';
import {makeVariedPalette, applyColorSpecs} from '../utils/colors';
import CustomPointer from "./CustomPointer.vue";
import EvidenceIcon, { type Verdict } from './EvidenceIcon.vue';

const LEVELS: HocrLevel[] = ['page', 'carea', 'block', 'line', 'word'];

const CONFIDENCE_COLOR = '255, 0, 0';
const CONFIDENCE_MIN_ALPHA = 0.08;
const CONFIDENCE_MAX_ALPHA = 0.4;

function getMinWconf(node: HocrNode): number {
  if ('words' in node) return node.words.length > 0 ? Math.min(...node.words.map(w => w.wconf)) : 100;
  if ('lines' in node) return node.lines.length > 0 ? Math.min(...node.lines.map(getMinWconf)) : 100;
  if ('blocks' in node) return node.blocks.length > 0 ? Math.min(...node.blocks.map(getMinWconf)) : 100;
  if ('wconf' in node) return node.wconf;
  return 100;
}

const props = withDefaults(defineProps<{
  page: Page;
  machineName: string;
  imageBaseUrl: string;

  showBlockHints?: boolean;
  /** Force every block's evidence open, instead of only the hovered one. */
  showAllEvidence?: boolean;
  showToolInfoBars?: boolean;
  showBadges?: boolean;
  showCropOverlay?: boolean;
  presentationOnly?: boolean;

  crop?: CropEdges;

  palette?: EditorPalette;
  pointerSettings?: PointerSettings;
  zoomRequest?: ZoomRequest;

  hocrLevel?: HocrLevel | null;
  careaLayers?: { flow: boolean; layout: boolean };
  dimLayers?: DimLayers;

  flows?: Record<string, FlowSchema>;
  layouts?: Record<string, LayoutSchema>;

  interactionUpdate?: PageInteractionUpdate;
  interactionClick?: PageInteractionClick;
  interactionDrag?: PageInteractionDrag;
}>(), {
  showCropOverlay: true,
  palette: () => DEFAULT_PALETTE,
  hocrLevel: null,
  presentationOnly: false,
  showBlockHints: false,
  showAllEvidence: false,
  dimLayers: () => ({
    flows: false,
    layouts: false,
    dimmedFlows: ref(new Set<string>()),
    dimmedLayouts: ref(new Set<string>()),
  }),
  zoomRequest: () => ({ mode: 'NoZoom' }),
  showToolInfoBars: true,
  showBadges: true,
});

const { hocrPage } = useHocrContext();
const selectedItemIds = inject<Ref<Set<string>>>('selectedItemIds',   ref(new Set()));
const indicatedItemId = inject<Ref<string | null>>('indicatedItemId', ref(null));
const selectedPageScan = inject<Ref<string | null>>('selectedPageScan', ref(null));

function isDimmed(item: OverlayItem) {
  if (item.level !== 'carea' && item.level !== 'block') return false;

  const { flows, layouts, dimmedFlows, dimmedLayouts } = props.dimLayers;

  if (flows && item.flow && dimmedFlows.value.has(item.flow)) {
    return true;
  }

  if (layouts && item.layout && dimmedLayouts.value.has(item.layout)) {
    return true;
  }

  return false;
}

function isItemSelected(id: string) {
  if (!selectedItemIds.value.has(id)) return false;
  if (selectedPageScan.value && selectedPageScan.value !== props.page.scan) return false;
  return true;
}

const imageWrapStyle = computed(() => {
  const style: any = {
    aspectRatio: `${viewWidth.value} / ${viewHeight.value}`,
  };
  if (props.zoomRequest.mode !== 'NoZoom') {
    style.width = '100%';
    style.overflow = 'hidden';
  }
  return style;
});

const imageStyle = computed(() => {
  if (props.zoomRequest.mode === 'NoZoom') {
    return {};
  }

  const widthPct = (props.page.scan_width / viewWidth.value) * 100;
  const heightPct = (props.page.scan_height / viewHeight.value) * 100;

  const leftPct = -(viewArea.value.left / viewWidth.value) * 100;
  const topPct = -(viewArea.value.top / viewHeight.value) * 100;

  return {
    position: 'absolute' as const,
    left: `${leftPct}%`,
    top: `${topPct}%`,
    width: `${widthPct}%`,
    height: `${heightPct}%`,
    maxWidth: 'none',
  };
});

const label = computed(() => props.page.name || props.page.scan);
const src = computed(() => {
  let url = props.imageBaseUrl + props.page.scan;
  if (applyProcessing.value) {
    const params = new URLSearchParams();
    params.append('processed', 'true');
    if (props.crop) {
      params.append('crop', `${props.crop.left},${props.crop.top},${props.crop.right},${props.crop.bottom}`);
    }
    url += '?' + params.toString();
  }
  return url;
});

const imageFrameRef = ref<HTMLElement | null>(null);
const imageWrapRef = ref<HTMLElement | null>(null);

const hocrBbox = computed((): PixelRect | null => {
  const page = hocrPage?.value;
  if (!page || page.careas.length === 0) return null;

  let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
  let found = false;

  for (const carea of page.careas) {
    const [l, t, r, b] = carea.bbox;
    left = Math.min(left, l);
    top = Math.min(top, t);
    right = Math.max(right, r);
    bottom = Math.max(bottom, b);
    found = true;
  }

  return found ? { left, top, right, bottom } : null;
});

function expandRegion(region: PixelRect, margin: number): PixelRect {
  const left = Math.max(0, region.left - margin);
  const top = Math.max(0, region.top - margin);
  const right = Math.min(props.page.scan_width, region.right + margin);
  const bottom = Math.min(props.page.scan_height, region.bottom + margin);

  return {
    left,
    top,
    right: Math.max(right, left + 1),
    bottom: Math.max(bottom, top + 1),
  };
}

// `crop` holds insets (pixels in from each edge); overlay geometry needs
// absolute scan coordinates.
const cropRect = computed((): PixelRect | null => props.crop
    ? cropEdgesToRect(props.crop, props.page.scan_width, props.page.scan_height)
    : null);

const viewArea = computed((): PixelRect => {
  const req = props.zoomRequest;
  if (req.mode === 'CropRegion' && cropRect.value) {
    return expandRegion(cropRect.value, req.margin);
  }
  if (req.mode === 'PageBBox' && hocrBbox.value) {
    return expandRegion(hocrBbox.value, req.margin);
  }
  if (req.mode === 'Custom' && req.area) {
    return { ...req.area };
  }
  return {
    left: 0,
    top: 0,
    right: props.page.scan_width,
    bottom: props.page.scan_height
  };
});

const viewWidth = computed(() => viewArea.value.right - viewArea.value.left);
const viewHeight = computed(() => viewArea.value.bottom - viewArea.value.top);

const pointerVisible = ref(false);
const pointerX = ref(0);
const pointerY = ref(0);
const showConfidence = ref(false);
// The processed scan is the page as the recogniser was given it, save for Block
// regions, which the server leaves showing: those were recognised in a pass of
// their own, so their text is on the page and white would be a lie.
const applyProcessing = ref(false);

// ── Drag-to-draw state ───────────────────────────────────────────────
const dragStart   = ref<{x: number; y: number} | null>(null);
const dragCurrent = ref<{x: number; y: number} | null>(null);
const isDragging    = ref(false);
const wasJustDragging = ref(false);

const dragRectStyle = computed(() => {
  if (!isDragging.value || !dragStart.value || !dragCurrent.value) return null;
  const x1 = Math.min(dragStart.value.x, dragCurrent.value.x);
  const y1 = Math.min(dragStart.value.y, dragCurrent.value.y);
  const x2 = Math.max(dragStart.value.x, dragCurrent.value.x);
  const y2 = Math.max(dragStart.value.y, dragCurrent.value.y);
  return {
    position: 'absolute' as const,
    left: mapLeftToPct(x1),
    top: mapTopToPct(y1),
    width: mapWidthToPct(x2 - x1),
    height: mapHeightToPct(y2 - y1),
    pointerEvents: 'none' as const,
    zIndex: 10,
  };
});

const colorByLevel = computed(() => [
  props.palette.careaOverlayColor,
  props.palette.blockOverlayColor,
  props.palette.lineOverlayColor,
  props.palette.wordOverlayColor,
]);

const KIND_TO_PALETTE_KEY: Record<string, string> = {
  'part': 'partColor',
  'chapter': 'h1Color',
  'section': 'h2Color',
  'subsection': 'h3Color',
  'subsubsection': 'h4Color',
  'subsubsubsection': 'h5Color',
  'subsubsubsubsection': 'h6Color',
  'paragraph': 'pColor',
  'image': 'imgColor',
  'table': 'tblColor',
  'list': 'lstColor',
};

const overlayItems = computed((): OverlayItem[] => {
  const page = hocrPage?.value;
  if (!page || !props.hocrLevel) return [];

  const activeIdx = LEVELS.indexOf(props.hocrLevel);
  const colors = colorByLevel.value;
  const colorVars = colors.map(color => makeVariedPalette(color));
  const items: OverlayItem[] = [];

  function colorFor(levelIdx: number, n: number, role: OverlayRole): string {
    if (role == 'child')
      return colorVars[levelIdx][n % 8];
    else
      return colorByLevel.value[levelIdx];
  }

  function roleFor(levelIdx: number): OverlayRole | null {
    const d = levelIdx - activeIdx;
    if (d === -1) return 'parent';
    if (d === 0) return 'active';
    if (d === 1) return 'child';
    if (levelIdx === 1 && (props.careaLayers?.flow || props.careaLayers?.layout)) return 'parent';
    return null;
  }

  function blockKindFor(block: HocrBlock): string {
    if(block.kind == 'part') return 'Part'
    if(block.kind == 'chapter') return 'H1'
    if(block.kind == 'section') return 'H2'
    if(block.kind == 'subsection') return 'H3'
    if(block.kind == 'subsubsection') return 'H4'
    if(block.kind == 'subsubsubsection') return 'H5'
    if(block.kind == 'subsubsubsubsection') return 'H6'
    if(block.kind == 'image') return 'IMG'
    if(block.kind == 'table') return 'TBL'
    if(block.kind == 'list') return 'LST'
    return 'P'
  }

  for (const [i, carea] of page.careas.entries()) {
    const cr = roleFor(1);
    if (cr) {
      let careaColor = colorFor(0, i, cr);
      if (props.careaLayers?.flow || props.careaLayers?.layout) {
        const specs = [];
        if (props.careaLayers?.flow && carea.flow && props.flows?.[carea.flow]) {
          const f = props.flows[carea.flow];
          if (f.color) specs.push(f.color);
        }
        if (props.careaLayers?.layout && carea.layout && props.layouts?.[carea.layout]) {
          const l = props.layouts[carea.layout];
          if (l.color) specs.push(l.color);
        }
        careaColor = applyColorSpecs(careaColor, specs);
      }

      items.push({
        id: carea.id,
        level: 'carea',
        index: i,
        bbox: carea.bbox,
        role: cr,
        color: careaColor,
        kind: null,
        wconf: getMinWconf(carea),
        flow: carea.flow,
        layout: carea.layout,
      });
    }

    for (const [j, block] of carea.blocks.entries()) {
      const br = roleFor(2);
      if (br) {
        let blockColor = colorFor(1, j, br);
        const paletteKey = KIND_TO_PALETTE_KEY[block.kind] || 'pColor';
        const spec = (props.palette as any)[paletteKey];
        if (spec) {
          blockColor = applyColorSpecs(blockColor, [spec]);
        }

        items.push({
          id: block.id,
          level: 'block',
          index: j,
          bbox: block.bbox,
          role: br,
          color: blockColor,
          kind: blockKindFor(block),
          wconf: getMinWconf(block),
          hints: block.hints,
          flow: carea.flow,
          layout: carea.layout,
          firstWordBbox: block.firstWordBbox,
          lastWordBbox: block.lastWordBbox,
        });
      }

      for (const [k, line] of block.lines.entries()) {
        const lr = roleFor(3);
        if (lr) items.push({
          id: line.id,
          level: 'line',
          index: k,
          bbox: line.bbox,
          role: lr,
          color: colorFor(2, k, lr),
          kind: null,
          wconf: getMinWconf(line),
        });

        for (const [l, word] of line.words.entries()) {
          const wr = roleFor(4);
          if (wr) items.push({
            id: word.id,
            level: 'word',
            index: l,
            bbox: word.bbox,
            role: wr,
            color: colorFor(3, l, wr),
            kind: null,
            lang: word.lang,
            wconf: word.wconf,
          });
        }
      }
    }
  }

  return items;
});

const cropLeft = computed(() => cropRect.value ? mapLeftToPct(cropRect.value.left) : '0%');
const cropTop = computed(() => cropRect.value ? mapTopToPct(cropRect.value.top) : '0%');
const cropRight = computed(() => cropRect.value ? mapRightToPct(cropRect.value.right) : '0%');
const cropBottom = computed(() => cropRect.value ? mapBottomToPct(cropRect.value.bottom) : '0%');

const cropAreaStyle = computed(() => ({
  position: 'absolute' as const,
  left: cropLeft.value,
  top: cropTop.value,
  right: cropRight.value,
  bottom: cropBottom.value,
  background: props.palette.keepColor,
  outline: `2px solid ${props.palette.keepColor}`,
  outlineOffset: '-1px',
  pointerEvents: 'none' as const,
}));
const topDiscardStyle = computed(() => ({
  position: 'absolute' as const,
  left: '0',
  top: '0',
  right: '0',
  height: cropTop.value,
  background: props.palette.discardColor,
  pointerEvents: 'none' as const,
}));
const bottomDiscardStyle = computed(() => ({
  position: 'absolute' as const,
  left: '0',
  right: '0',
  bottom: '0',
  height: cropBottom.value,
  background: props.palette.discardColor,
  pointerEvents: 'none' as const,
}));
const leftDiscardStyle = computed(() => ({
  position: 'absolute' as const,
  left: '0',
  top: cropTop.value,
  bottom: cropBottom.value,
  width: cropLeft.value,
  background: props.palette.discardColor,
  pointerEvents: 'none' as const,
}));
const rightDiscardStyle = computed(() => ({
  position: 'absolute' as const,
  right: '0',
  top: cropTop.value,
  bottom: cropBottom.value,
  width: cropRight.value,
  background: props.palette.discardColor,
  pointerEvents: 'none' as const,
}));

function changePointerState(inside: boolean) {
  if (props.presentationOnly) return;
  pointerVisible.value = props.pointerSettings ? inside : false;
  if (!inside) {
    dragStart.value = null;
    dragCurrent.value = null;
    isDragging.value = false;
  }
}

function handleMouseDown(e: MouseEvent) {
  if (props.presentationOnly || !props.interactionDrag) return;
  const point = getScanPointForEvent(e);
  if (point) {
    dragStart.value = point;
    dragCurrent.value = point;
    isDragging.value = false;
  }
}

function handleMouseUp(e: MouseEvent) {
  if (props.presentationOnly) return;
  if (isDragging.value && dragStart.value && props.interactionDrag) {
    const point = getScanPointForEvent(e);
    if (point) {
      props.interactionDrag(dragStart.value.x, dragStart.value.y, point.x, point.y);
    }
    wasJustDragging.value = true;
  }
  dragStart.value = null;
  dragCurrent.value = null;
  isDragging.value = false;
}

function updateDragState(event: MouseEvent) {
  // Update drag rect while dragging
  if (dragStart.value) {
    const point = getScanPointForEvent(event);
    if (point) {
      dragCurrent.value = point;
      const dx = point.x - dragStart.value.x;
      const dy = point.y - dragStart.value.y;
      if (Math.abs(dx) > 3 || Math.abs(dy) > 3) isDragging.value = true;
    }
  }
}

function updatePointerAction(event: MouseEvent) {
  if (props.presentationOnly) return;

  pointerX.value = event.clientX;
  pointerY.value = event.clientY;

  updateDragState(event);

  if (!hocrPage?.value) return;
  if (!props.interactionUpdate) return;

  const page: HocrPage = hocrPage.value

  if (props.interactionUpdate) {
    const pagePoint = getScanPointForEvent(event);
    if (!pagePoint)
      return;

    if (props.hocrLevel == null) {

      if (props.interactionUpdate) {
        props.interactionUpdate(pagePoint.x, pagePoint.y, [], null, [null, null], [null, null]);
      }

    } else {

      const hitItems = overlayItems.value.filter(item =>
          item.level === props.hocrLevel && bboxContainsPoint(item.bbox, pagePoint.x, pagePoint.y)
      );

      let active: HocrNode | null = null;
      if (hitItems.length == 1)
        active = findItem(page, hitItems[0].id);

      let siblings: (HocrCarea | HocrBlock | HocrLine | HocrWord)[] = []

      // If in block, line or word mode, we should search inside the parent item.
      if (props.hocrLevel != null && props.hocrLevel !== 'carea') {

        const parentLevel = getParentLevel(props.hocrLevel);
        const inWhichParent = overlayItems.value.filter(item =>
            bboxContainsPoint(item.bbox, pagePoint.x, pagePoint.y) && item.level === parentLevel
        );

        if (inWhichParent.length > 0) {
          const parent = findItem(page, inWhichParent[0].id);
          if (parent) {
            siblings = getChildren(parent);
          }
        }
      } else {
        siblings = hocrPage.value.careas;
      }

      let betweenSiblings = findSiblingsAroundCursor(
          siblings,
          pagePoint.x,
          pagePoint.y,
          8,
      );

      let childrenElements = active ? getChildren(active) : [];

      let betweenSubSiblings = findSiblingsAroundCursor(
          childrenElements,
          pagePoint.x,
          pagePoint.y,
          8,
      )

      props.interactionUpdate(
          pagePoint.x,
          pagePoint.y,
          hitItems,
          active,
          betweenSiblings,
          betweenSubSiblings,
      );
    }
  }
}

function performPendingAction() {
  if (props.presentationOnly) return;
  if (wasJustDragging.value) {
    wasJustDragging.value = false;
    return;
  }
  props.interactionClick?.();
}

function getScanPointForEvent(event: MouseEvent): { x: number; y: number } | null {
  const imageWrap = imageWrapRef.value;
  const imageFrame = imageFrameRef.value;

  if (!imageWrap || !imageFrame) return null;

  const frameRect = imageFrame.getBoundingClientRect();

  const clientX = clamp(event.clientX, frameRect.left, frameRect.right);
  const clientY = clamp(event.clientY, frameRect.top, frameRect.bottom);

  const imageRect = imageWrap.getBoundingClientRect();

  const imageX = clamp(clientX - imageRect.left, 0, imageRect.width);
  const imageY = clamp(clientY - imageRect.top, 0, imageRect.height);

  const scanX = imageRect.width > 0
      ? Math.round((imageX / imageRect.width) * viewWidth.value) + viewArea.value.left
      : viewArea.value.left;

  const scanY = imageRect.height > 0
      ? Math.round((imageY / imageRect.height) * viewHeight.value) + viewArea.value.top
      : viewArea.value.top;

  return {
    x: clamp(scanX, 0, props.page.scan_width),
    y: clamp(scanY, 0, props.page.scan_height),
  };
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function mapLeftToPct(value: number): string {
  return viewWidth.value > 0
      ? `${((value - viewArea.value.left) / viewWidth.value) * 100}%`
      : '0%';
}

function mapTopToPct(value: number): string {
  return viewHeight.value > 0
      ? `${((value - viewArea.value.top) / viewHeight.value) * 100}%`
      : '0%';
}

function mapRightToPct(value: number): string {
  return viewWidth.value > 0
      ? `${((viewArea.value.right - value) / viewWidth.value) * 100}%`
      : '0%';
}

function mapBottomToPct(value: number): string {
  return viewHeight.value > 0
      ? `${((viewArea.value.bottom - value) / viewHeight.value) * 100}%`
      : '0%';
}

function mapWidthToPct(value: number): string {
  return viewWidth.value > 0
      ? `${(value / viewWidth.value) * 100}%`
      : '0%';
}

function mapHeightToPct(value: number): string {
  return viewHeight.value > 0
      ? `${(value / viewHeight.value) * 100}%`
      : '0%';
}

function getHintColor(type: HintType) {
  if (type === 'dropcap') return props.palette.hintDropcapColor;
  if (type === 'image') return props.palette.hintImageColor;
  if (type === 'callout') return props.palette.hintCalloutColor;
  if (type === 'garbage') return props.palette.hintGarbageColor;
  if (type === 'block') return props.palette.hintBlockColor;
  return '#000000';
}

function getEvidenceClass(ev: Evidence) {
  if (typeof ev === 'string') {
    return `ev-${ev}`;
  }
  const key = Object.keys(ev)[0];
  const val = (ev as any)[key];
  return `ev-${key} ev-val-${val}`;
}

function getEvidenceValue(ev: Evidence): boolean | null {
  if (typeof ev === 'string') return null;
  if ('suggested' in ev) return ev.suggested;
  if ('determined' in ev) return ev.determined;
  if ('assigned' in ev) return ev.assigned;
  return null;
}

/** True once a test has actually said something, rather than "untested". */
function hasEvidence(ev?: Evidence): boolean {
  return !!ev && ev !== 'untested';
}

/** The evidence behind one edge's verdict: the neighbour quarrel if there is
 *  one, otherwise this block's own conclusion. */
function verdictEvidence(hints: HocrBlockHints, edge: 'preceding' | 'following'): Evidence | undefined {
  const conflict = edge === 'preceding' ? hints.conflict_with_preceding : hints.conflict_with_following;
  if (conflictStrength(conflict)) return conflict;
  return edge === 'preceding' ? hints.break_from_preceding : hints.break_from_following;
}

/** True when the two sides of an edge contradict each other. The boolean of a
 *  conflict hint means "a conflict exists", so only a true one counts. */
function conflictStrength(ev?: Evidence): 'hard' | 'soft' | null {
  if (!ev || typeof ev === 'string') return null;
  if ('determined' in ev) return ev.determined ? 'hard' : null;
  if ('assigned' in ev) return ev.assigned ? 'hard' : null;
  if ('suggested' in ev) return ev.suggested ? 'soft' : null;
  return null;
}

/** Folds everything known about one edge into the single thing we draw. */
function verdictFor(hints: HocrBlockHints, edge: 'preceding' | 'following'): Verdict | null {
  const conflict = edge === 'preceding' ? hints.conflict_with_preceding : hints.conflict_with_following;
  if (conflictStrength(conflict)) return 'conflict';

  const own = edge === 'preceding' ? hints.break_from_preceding : hints.break_from_following;
  if (own === 'error') return 'error';
  if (own === 'undetermined') return 'undetermined';

  const val = own ? getEvidenceValue(own) : null;
  if (val === null) return null;
  return val ? 'break' : 'continue';
}

function verdictClass(hints: HocrBlockHints, edge: 'preceding' | 'following'): string {
  const verdict = verdictFor(hints, edge);
  if (!verdict) return '';
  if (verdict === 'conflict') {
    return `ev-conflict-${conflictStrength(
        edge === 'preceding' ? hints.conflict_with_preceding : hints.conflict_with_following,
    )}`;
  }
  if (verdict === 'error') return 'ev-error';
  if (verdict === 'undetermined') return 'ev-undetermined';
  return getEvidenceClass(
      (edge === 'preceding' ? hints.break_from_preceding : hints.break_from_following)!,
  );
}

const precedingTests = [
  { key: 'test_y_reverse', kind: 'y_reverse' },
  { key: 'test_preceding_terminal', kind: 'preceding_terminal' },
] as const;

const followingTests = [
  { key: 'test_y_advance', kind: 'y_advance' },
  { key: 'test_following_terminal', kind: 'following_terminal' },
  { key: 'test_hyphenation', kind: 'hyphenation' },
] as const;

function overlayItemAlignWithWord(item: OverlayItem, wordBbox: HocrBbox, type: 'indent' | 'dedent') {
  const [bl, bt, br, bb] = item.bbox;
  const [wl, wt, wr, wb] = wordBbox;

  const bw = br - bl;
  const bh = bb - bt;

  if (bw === 0 || bh === 0) return {};

  // Anchored to the word, then pushed off its line -- down for the first word,
  // up for the last -- so the mark still points at the measured edge without
  // landing in the corner where the verdict marker lives.
  if (type === 'indent') {
    return {
      left: `${((wl - bl) / bw) * 100}%`,
      top: `${((wt - bt) / bh) * 100}%`,
      transform: 'translate(-70%, 80%)',
    };
  } else {
    return {
      left: `${((wr - bl) / bw) * 100}%`,
      top: `${((wb - bt) / bh) * 100}%`,
      transform: 'translate(-30%, -180%)',
    };
  }
}

function hintStyle(hint: Hint) {
  const color = getHintColor(hint.type);
  return {
    position: 'absolute' as const,
    left: mapLeftToPct(hint.area.left),
    top: mapTopToPct(hint.area.top),
    right: mapRightToPct(hint.area.right),
    bottom: mapBottomToPct(hint.area.bottom),
    pointerEvents: 'none' as const,
    border: `1px solid ${color}`,
    background: `color-mix(in srgb, ${color} 40%, transparent)`
  };
}

function overlayItemStyle(item: OverlayItem) {
  const [l, t, r, b] = item.bbox;
  const style: any = {
    position: 'absolute' as const,
    left: mapLeftToPct(l),
    top: mapTopToPct(t),
    width: mapWidthToPct(r - l),
    height: mapHeightToPct(b - t),
    '--hocr-color': item.color,
  };

  if (item.role === 'active') {
    const isHighLevel = item.level === 'carea' || item.level === 'block';
    if (isHighLevel) {
      style.background = `color-mix(in srgb, ${item.color} 15%, transparent)`;
      style.outline = `2px solid ${item.color}`;
      style['--info-display'] = 'inline-flex';
    } else {
      style.background = 'transparent';
      style.outline = `1px solid color-mix(in srgb, ${item.color} 25%, transparent)`;
      style['--info-display'] = 'none';
    }
  } else if (item.role === 'parent') {
    const isCareaHighlight = item.level === 'carea' && (props.careaLayers?.flow || props.careaLayers?.layout);
    if (isCareaHighlight) {
      const isLineOrWordMode = props.hocrLevel === 'line' || props.hocrLevel === 'word';
      style.background = isLineOrWordMode ? 'transparent' : `color-mix(in srgb, ${item.color} 15%, transparent)`;
      style.outline = `1px dotted color-mix(in srgb, ${item.color} 25%, transparent)`;
      const isImmediateParent = props.hocrLevel && LEVELS.indexOf(item.level) === LEVELS.indexOf(props.hocrLevel) - 1;
      if (!isImmediateParent) {
        style.pointerEvents = 'none';
      }
    } else {
      style.background = 'transparent';
      style.outline = `1px dotted color-mix(in srgb, ${item.color} 25%, transparent)`;
    }
  } else {
    style.background = 'transparent';
  }

  if (showConfidence.value && item.role === 'active' && item.wconf !== undefined) {
    const rawAlpha = (1 - item.wconf / 100) * CONFIDENCE_MAX_ALPHA;
    const alpha = item.wconf < 100 ? Math.max(rawAlpha, CONFIDENCE_MIN_ALPHA) : 0;
    style.background = `rgba(${CONFIDENCE_COLOR}, ${alpha})`;
  }

  return style;
}


</script>

<style scoped>

.interactive-area {
  position: relative;
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.cursor-mode-off {
  cursor: none;
}

.interactive-area--minimal {
  pointer-events: none;
}

.page-canvas-toolbar {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  padding: 0.1rem 0.75rem;
  background: var(--color-surface, #fff);
  border-bottom: 1px solid var(--color-border, #dee2e6);
  font-size: 0.85rem;
  min-height: 1.5rem;
}

.page-canvas {
  min-width: 0;
  min-height: 0;
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--color-bg, #f8f9fa);
}

.page-canvas-image-frame {
  min-width: 0;
  min-height: 0;
  flex: 1 1 auto;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  overflow: auto;
  padding: 1rem;
}

.page-canvas--hide-toolbars .page-canvas-image-frame {
  padding: 5px;
}

.page-canvas--hide-toolbars .page-canvas-toolbar,
.page-canvas--hide-toolbars .page-canvas-info {
  position: absolute;
  left: 0;
  right: 0;
  z-index: 20;
  opacity: 0;
  transition: opacity 0.2s;
  pointer-events: none;
}

.page-canvas--hide-toolbars .page-canvas-toolbar {
  top: 0;
}

.page-canvas--hide-toolbars .page-canvas-info {
  bottom: 0;
}

.page-canvas--hide-toolbars:hover .page-canvas-toolbar,
.page-canvas--hide-toolbars:hover .page-canvas-info {
  opacity: 1;
  pointer-events: auto;
}

.page-canvas-image-wrap {
  position: relative;
  max-width: 100%;
  flex: 0 0 auto;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.18);
  background: var(--color-surface, #fff);
}

.page-canvas-image {
  display: block;
  max-width: 100%;
  height: auto;
  user-select: none;
}

.page-canvas-info {
  flex: 0 0 auto;
  display: flex;
  align-items: baseline;
  justify-content: center;
  gap: 0.35rem;
  min-height: 1.2rem;
  padding: 0.35rem 0.75rem;
  border-top: 1px solid var(--color-border, #dee2e6);
  background: var(--color-surface, #fff);
  color: var(--color-text, #212529);
  font-size: 0.85rem;
}

.page-canvas-hint {
  color: var(--color-text-dimmed, #a2acb6);
  font-size: 0.8em;
}

.page-canvas-unnamed {
  color: var(--color-text-dimmed, #a2acb6);
  font-style: italic;
}

.preview-discard,
.preview-crop-area,
.hint-overlay {
  box-sizing: border-box;
}

.hocr-overlay {
  --hocr-color: transparent;
  --info-display: none;
  box-sizing: border-box;
}

.hocr-overlay-item-info {
  position: absolute;
  right: 100%;
  top: -0.25rem;
  z-index: 2;
  max-width: calc(100% - 0.5rem);
  display: var(--info-display, none);
  align-items: center;
  gap: 0.25rem;
  padding: 0.15rem 0.4rem;
  border: 1px solid color-mix(in srgb, var(--hocr-color) 75%, white);
  border-radius: 999px;
  background: color-mix(in srgb, var(--hocr-color) 88%, black);
  box-shadow: 0 1px 4px rgba(15, 23, 42, 0.25);
  color: white;
  font-size: 0.65rem;
  font-weight: 700;
  line-height: 1.2;
  text-align: center;
  white-space: nowrap;
  pointer-events: none;
}

.hocr-overlay-item-kind {
  font-size: 0.65rem;
  font-weight: 800;
  line-height: 1.2;
}

.hocr-overlay-item-index {
  flex: 0 0 auto;
  opacity: 0.85;
  font-weight: 400;
}

.hocr-overlay-item-id {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", monospace;
  font-size: 0.55rem;
  font-weight: 400;
}

.hocr-overlay-item-lang {
  opacity: 0.7;
  font-weight: 400;
}

.hocr-overlay-item-wconf {
  color: #fbbf24;
}

/* N-1: parent context — faint dashed outline, no fill, interactive on hover */
/*noinspection CssUnusedSymbol*/
.hocr-overlay--parent {
  outline: 2px dotted var(--hocr-color);
  outline-offset: 0.2rem;
  opacity: 1;
}

/*noinspection CssUnusedSymbol*/
.hocr-overlay--parent:hover {
  outline: 2px dotted var(--hocr-color) !important;
  background: color-mix(in srgb, var(--hocr-color) 10%, transparent) !important;
  opacity: 1 !important;
}

/* N: active level — solid outline + translucent fill */
/*noinspection CssUnusedSymbol*/
.hocr-overlay--active {
  outline: 2px solid var(--hocr-color);
  background: color-mix(in srgb, var(--hocr-color) 15%, transparent);
  opacity: 1;
}

/* N: active level — solid outline + translucent fill */
/*noinspection CssUnusedSymbol*/
.hocr-overlay--active:hover {
  outline: 2px solid var(--hocr-color) !important;
  background: color-mix(in srgb, var(--hocr-color) 45%, transparent) !important;
}

.hocr-overlay:hover > .hocr-overlay-item-info,
.hocr-overlay--indicated > .hocr-overlay-item-info {
  display: inline-flex !important;
}

/* Selected item — stronger outline + hover-level fill, stays regardless of hover */
.hocr-overlay--selected {
  outline: 3px solid var(--hocr-color) !important;
  background: color-mix(in srgb, var(--hocr-color) 45%, transparent) !important;
  opacity: 1 !important;
}

/* Indicated item — outline-only highlight from outline hover, no fill */
.hocr-overlay--indicated {
  outline: 2px dashed var(--hocr-color) !important;
  opacity: 1 !important;
}

.hocr-dimmed-overlay {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  background-color: rgba(255, 255, 255, 0.5);
  pointer-events: none;
}

/* N+1: children — lighter fill, thin outline, selectable */
.hocr-overlay--child {
  pointer-events: none;
  outline: 1px solid var(--hocr-color);
  outline-offset: -0.2rem;
  opacity: 0.35;
  transition: opacity 120ms ease;
}


.drag-rect {
  box-sizing: border-box;
  border: 2px dashed rgba(120, 202, 61, 0.9);
  background: rgba(120, 202, 61, 0.12);
}

.hocr-block-hints {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  pointer-events: none;
}

.hocr-block-evidence {
  position: absolute;
  line-height: 1;
  z-index: 5;
  display: flex;
  align-items: center;
  justify-content: center;
  /* The scan shows through everything, so each mark carries its own halo. */
  filter: drop-shadow(0 0 1.5px white) drop-shadow(0 0 1.5px white);
}

.hocr-block-hints-container {
  position: absolute;
  left: 50%;
  display: flex;
  gap: 0.3rem;
  z-index: 5;
  pointer-events: none;
}

/* Clear of the block edge, so the top container of one block and the bottom
   container of the next cannot land on the same line. */
.hocr-block-hints-container--top {
  top: 0;
  transform: translate(-50%, -115%);
}

.hocr-block-hints-container--bottom {
  bottom: 0;
  transform: translate(-50%, 115%);
}

.hocr-block-hints-container .hocr-block-evidence {
  position: relative;
}

/* The two verdict markers take opposite corners -- top-left for the preceding
   edge, bottom-right for the following one. Diagonally opposed means even a
   one-line block's pair cannot collide, and straddling the corner keeps them
   clear of the text without reaching into the neighbouring page of the slider.
   Position says which edge and nothing else: it must never shift with the
   verdict, or the eye reads the movement as meaning. */
.hocr-block-evidence--preceding {
  top: 0;
  left: 0;
  transform: translate(-50%, -50%);
}

.hocr-block-evidence--following {
  bottom: 0;
  right: 0;
  transform: translate(50%, 50%);
}

/* Positioned inline by overlayItemAlignWithWord(), which owns their transform. */
.hocr-block-evidence--indent,
.hocr-block-evidence--dedent {
  opacity: 0.95;
}

/* The reasoning stays out of the way until you ask for it, by pointing at a
   block or selecting one. Only ever one block at a time, which is what keeps
   the page legible. */
.hocr-block-evidence-group {
  position: absolute;
  inset: 0;
  display: none;
}

.hocr-overlay:hover .hocr-block-evidence-group,
.hocr-overlay--selected .hocr-block-evidence-group,
.page-canvas--all-evidence .hocr-block-evidence-group {
  display: block;
}

/* Evidence colors aligned with HocrOutline.vue (True=Orange, False=Sky).
   Strength is drawn into the icon itself; colour only carries the direction. */
.ev-val-true.ev-suggested { color: var(--sl-color-orange-500); }
.ev-val-true.ev-determined { color: var(--sl-color-orange-600); }
.ev-val-true.ev-assigned { color: var(--sl-color-orange-700); }

.ev-val-false.ev-suggested { color: var(--sl-color-sky-500); }
.ev-val-false.ev-determined { color: var(--sl-color-sky-600); }
.ev-val-false.ev-assigned { color: var(--sl-color-sky-700); }

.ev-error,
.ev-conflict-hard { color: var(--sl-color-red-600); }
.ev-conflict-soft { color: var(--sl-color-red-500); opacity: 0.7; }

.ev-undetermined { color: var(--sl-color-neutral-500); }

img {
  -webkit-user-select: none;
  user-select: none;
  -webkit-touch-callout: none;
}
</style>