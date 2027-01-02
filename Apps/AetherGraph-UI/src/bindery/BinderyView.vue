<!-- src/bindery/BinderyView.vue -->
<template>
  <RouterView v-slot="{ Component }">
    <component
        :is="Component"
        :machine-name="machineName"
        :project-name="projectName"
    />
  </RouterView>
</template>

<script setup lang="ts">
import { RouterView } from 'vue-router';

/**
 * The Bindery: the shell its modes are children of.
 *
 * Thinner than the Codex's and the Folios', and for the reason the group has no
 * `:page` in any of its routes: binding a book is a thing done to the whole of
 * it, so there is no current page for the shell to hand down.
 */
defineProps<{
  machineName: string;
  projectName: string;
}>();
</script>
