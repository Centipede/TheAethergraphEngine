<template>
  <div class="crop">
    <p v-if="state === 'loading'" class="crop-note muted">
      Looking for <code>{{ elementId }}</code>…
    </p>

    <p v-else-if="state === 'gone'" class="crop-note">
      <code>{{ elementId }}</code> is no longer on this page.
      <span class="muted">
        hOCR ids are renumbered whenever areas are merged, split or rescanned, so an
        id filed earlier can point at nothing.
      </span>
    </p>

    <p v-else-if="state === 'no-page'" class="crop-note">
      This page is not in the book any more.
    </p>

    <template v-else-if="box && page">
      <div class="crop-frame" :style="frameStyle">
        <img :src="src" :alt="`${elementId} on ${page.name || page.scan}`" :style="imageStyle">
      </div>
      <p class="crop-caption muted">
        <code>{{ elementId }}</code>
        <span>{{ box.level }}</span>
        <span v-if="box.text" class="crop-text">“{{ box.text }}”</span>
      </p>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { Page } from '../../types';
import { useWorkPreviewContext, type ElementBox } from '../../composables/useWorkPreviews';

const props = defineProps<{
  machineName: string;
  /** The page's scan stem. */
  stem: string;
  elementId: string;
  /** Longest edge of the frame, in CSS pixels. */
  maxWidth?: number;
  maxHeight?: number;
}>();

const { elementBox, pageOf, loading: pagesLoading } = useWorkPreviewContext();

type State = 'loading' | 'ready' | 'gone' | 'no-page';

const state = ref<State>('loading');
const box = ref<ElementBox | null>(null);

const page = computed<Page | undefined>(() => pageOf(props.stem));

/** Scan pixels of margin around the element, so it is not flush to the edge. */
const PADDING = 14;

/** Never blow a word up past this: beyond it the scan is only mush. */
const MAX_ZOOM = 4;

// The page database is fetched by the Work page and may not have arrived when
// a tile first renders, so the resolved page is part of what is watched. Were
// it not, a crop that happened to mount first would say the page had been
// deleted and never reconsider.
watch(
    () => [props.machineName, props.stem, props.elementId, page.value?.scan ?? '', pagesLoading.value].join('|'),
    async () => {
      state.value = 'loading';
      box.value = null;

      if (pagesLoading.value) return;

      if (!page.value) {
        state.value = 'no-page';
        return;
      }

      const found = await elementBox(props.stem, props.elementId);
      if (!found) {
        state.value = 'gone';
        return;
      }
      box.value = found;
      state.value = 'ready';
    },
    { immediate: true },
);

/**
 * The crop is done with CSS, not by the server: the processed scan is masked
 * rather than resized, so hOCR coordinates are coordinates in the image that
 * `?processed=true` returns, and a window onto it is all that is needed.
 */
const geometry = computed(() => {
  if (!box.value || !page.value) return null;

  const [left, top, right, bottom] = box.value.bbox;
  const width = Math.max(1, right - left + PADDING * 2);
  const height = Math.max(1, bottom - top + PADDING * 2);

  const maxWidth = props.maxWidth ?? 520;
  const maxHeight = props.maxHeight ?? 260;
  const scale = Math.min(maxWidth / width, maxHeight / height, MAX_ZOOM);

  return {
    scale,
    frameWidth: width * scale,
    frameHeight: height * scale,
    offsetLeft: (left - PADDING) * scale,
    offsetTop: (top - PADDING) * scale,
  };
});

const frameStyle = computed(() => {
  const g = geometry.value;
  if (!g) return {};
  return { width: `${Math.round(g.frameWidth)}px`, height: `${Math.round(g.frameHeight)}px` };
});

const imageStyle = computed(() => {
  const g = geometry.value;
  if (!g || !page.value) return {};
  return {
    position: 'absolute' as const,
    left: `${-Math.round(g.offsetLeft)}px`,
    top: `${-Math.round(g.offsetTop)}px`,
    width: `${Math.round(page.value.scan_width * g.scale)}px`,
    maxWidth: 'none',
  };
});

/**
 * The scan as the user sees it: their crop and processing applied, and every
 * hint whited out but a Block. A Block's text was recognised and so can be the
 * subject of a work item, and a crop of white would hide the very thing the
 * reader is being asked to look at.
 */
const src = computed(() => {
  if (!page.value) return '';
  const crop = page.value.crop_edges;
  const params = new URLSearchParams({ processed: 'true' });
  if (crop) {
    params.append('crop', `${crop.left},${crop.top},${crop.right},${crop.bottom}`);
  }
  return `/media/projects/${props.machineName}/pages/scans/${page.value.scan}?${params}`;
});
</script>

<style scoped>
.crop {
  margin: 0.5rem 0;
}

.crop-frame {
  position: relative;
  overflow: hidden;
  background: var(--color-bg-muted, #f1f3f5);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
}

.crop-caption {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin: 0.25rem 0 0;
  font-size: 0.75rem;
}

.crop-text {
  font-style: italic;
}

.crop-note {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.4;
}

.muted {
  color: var(--color-text-muted);
}
</style>
