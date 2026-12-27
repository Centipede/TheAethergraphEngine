<template>
  <CompileWorkspace
      :machine-name="machineName"
      :project-name="projectName"
      :panels="panels"
  />
</template>

<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue';
import CompileWorkspace from '../components/CompileWorkspace.vue';
import { usePersistentPanels } from '../composables/usePersistentPanels';
import { usePanelVisibilityContext } from '../composables/usePanelVisibility';

/**
 * The Codex's compile mode: a section read back out of the pages that carry it.
 *
 * Thin by design, like the structure mode beside it. Everything that makes it a
 * workspace is in `CompileWorkspace`; what a mode owns is which panels it opens
 * on and the registration that puts them in the nav bar's panel menu.
 *
 * No `:page` in its route, for the same reason Structure has none: a section
 * spans whatever pages it spans, and a screen about sections has no current
 * page to carry.
 */
defineProps<{
  machineName: string;
  projectName: string;
}>();

const panels = usePersistentPanels('panels.codex-compile', {
  'section-table': true,
  'compiled-section': true,
  tools: true,
  'work-items': false,
});

const { setActivePanels } = usePanelVisibilityContext();

onMounted(() => setActivePanels(panels));
onUnmounted(() => setActivePanels(null));
</script>

<style scoped>
</style>
