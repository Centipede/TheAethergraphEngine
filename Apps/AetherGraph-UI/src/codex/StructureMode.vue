<template>
  <StructureWorkspace
      :machine-name="machineName"
      :project-name="projectName"
      :panels="panels"
  />
</template>

<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue';
import StructureWorkspace from '../components/StructureWorkspace.vue';
import { usePersistentPanels } from '../composables/usePersistentPanels';
import { usePanelVisibilityContext } from '../composables/usePanelVisibility';

/**
 * The Codex's structure mode: the whole book's section tree, which is the one
 * job here that no page screen can do.
 *
 * Thin by design. Everything that makes it a workspace is in
 * `StructureWorkspace`; what a mode owns is which panels it opens on and the
 * registration that puts them in the nav bar's panel menu -- the same contract
 * every Folios and Ingestor mode keeps.
 */
defineProps<{
  machineName: string;
  projectName: string;
}>();

const panels = usePersistentPanels('panels.codex-structure', {
  'section-structure': true,
  'section-table': true,
  'section-editor': true,
  tools: true,
  'work-items': false,
});

const { setActivePanels } = usePanelVisibilityContext();

onMounted(() => setActivePanels(panels));
onUnmounted(() => setActivePanels(null));
</script>

<style scoped>
</style>
