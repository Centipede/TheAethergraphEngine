<template>
  <ExportWorkspace
      :machine-name="machineName"
      :project-name="projectName"
      :panels="panels"
  />
</template>

<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue';
import ExportWorkspace from '../components/ExportWorkspace.vue';
import { usePersistentPanels } from '../composables/usePersistentPanels';
import { usePanelVisibilityContext } from '../composables/usePanelVisibility';

/**
 * The Bindery's export mode: the whole book, written out of the compilations
 * the Codex has already made.
 *
 * Thin by design, like the Codex's modes. Everything that makes it a workspace
 * is in `ExportWorkspace`; what a mode owns is which panels it opens on and the
 * registration that puts them in the nav bar's panel menu.
 *
 * No `:page` in its route: an export is of the book.
 */
defineProps<{
  machineName: string;
  projectName: string;
}>();

const panels = usePersistentPanels('panels.bindery-export', {
  'export-spine': true,
  tools: true,
  'work-items': false,
});

const { setActivePanels } = usePanelVisibilityContext();

onMounted(() => setActivePanels(panels));
onUnmounted(() => setActivePanels(null));
</script>

<style scoped>
</style>
