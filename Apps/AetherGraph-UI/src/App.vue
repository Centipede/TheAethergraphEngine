<template>
  <div class="vue-app-root">
    <NavBar
        :machineName="machineName"
        :projectName="projectName"
        :panels="activePanels"
        :open-work-items="openWorkItems"
        @toggle-panel="togglePanel"
    />
    <RouterView v-slot="{ Component, route }">
      <component
          :is="Component"
          :panels="activePanels"
          :machine-name="machineName"
          :project-name="projectName"
          :initial-page-stem="route.params.page ? String(route.params.page) : undefined"
      />
    </RouterView>

    <sl-alert ref="errorAlertRef" variant="danger" closable duration="5000">
      <sl-icon slot="icon" name="exclamation-octagon"></sl-icon>
      <strong>Error</strong><br />
      {{ errorMessage }}
    </sl-alert>
  </div>
</template>

<script setup lang="ts">
import {computed, ref, provide, nextTick, onMounted, onUnmounted, watch} from 'vue';
import {RouterView, useRoute, useRouter} from 'vue-router';
import { useHead } from '@unhead/vue';
import NavBar from "./components/NavBar.vue";
import type {PanelId} from './types';
import { providePanelVisibilityContext } from './composables/usePanelVisibility';
import { provideActiveProjectContext } from './composables/useActiveProject';
import { provideAgentFocusContext } from './composables/useAgentFocus';
import { provideWorkNotesContext } from './composables/useWorkNotes';
import { isTypingElement } from './utils/dom';

const route = useRoute();
const router = useRouter();

useHead({
  titleTemplate: '%s | AetherGraph',
  link: [
    { rel: 'icon', type: 'image/svg+xml', href: '/icons/aethergraph-small.svg' }
  ]
});

const machineName = computed(() => String(route.params.machineName ?? ''));
const { activeProjectName } = provideActiveProjectContext(machineName);
const projectName = activeProjectName;

const { activePanels } = providePanelVisibilityContext();

// Follow an agent through the book.
//
// Watches `seq` rather than the focus object, so the view moves when the agent moves to a
// new page and does not fight the user if they navigate somewhere else in between: the
// next set_focus brings them back, nothing else does.
const { focus: agentFocus } = provideAgentFocusContext();

// The project's work items, so the nav bar can show how many are outstanding
// from anywhere in the project. Given the agent's sequence number, it also
// refetches when an agent moves -- an agent filing items while the user watches
// is the one case where the queue changes without them touching anything. The
// focus context is provided above rather than injected, because a component
// cannot inject what it provides itself.
const { openCount: openWorkItems } = provideWorkNotesContext(
    machineName,
    computed(() => agentFocus.value?.seq),
);

watch(
    () => agentFocus.value?.seq,
    (seq) => {
      const target = agentFocus.value;
      if (seq === undefined || !target) return;

      const name = `folios-${target.mode}`;
      const alreadyThere =
          route.name === name &&
          String(route.params.machineName ?? '') === target.machine_name &&
          String(route.params.page ?? '') === target.page;
      if (alreadyThere) return;

      void router.push({
        name,
        params: { machineName: target.machine_name, page: target.page },
      });
    }
);

const errorAlertRef = ref<HTMLElement & { toast: () => void } | null>(null);
const errorMessage = ref('');

function showError(msg: string) {
  errorMessage.value = msg;
  nextTick(() => {
    errorAlertRef.value?.toast();
  });
}

provide('showError', showError);

function togglePanel(panelId: PanelId) {
  if (!activePanels.value) return;
  activePanels.value[panelId] = !activePanels.value[panelId];
}

function handleAutoBlur(e: MouseEvent) {
  const target = e.target as HTMLElement;
  const button = target.closest?.('button, [role="button"], sl-button, sl-radio-button, sl-switch, sl-checkbox');
  if (button && !isTypingElement(button)) {
    (button as HTMLElement).blur();
  }
}

onMounted(() => {
  document.addEventListener('mouseup', handleAutoBlur);
});

onUnmounted(() => {
  document.removeEventListener('mouseup', handleAutoBlur);
});

</script>

<style>
.vue-app-root {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  background: var(--color-bg, #f8f9fa);
  font-family: var(--sl-font-sans, sans-serif);
  color: var(--color-text, #212529);
}
</style>
