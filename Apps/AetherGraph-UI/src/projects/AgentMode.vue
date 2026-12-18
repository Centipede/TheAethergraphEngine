<!-- src/projects/AgentMode.vue -->
<template>
  <div class="agent-page">
    <header class="page-header">
      <div class="header-main">
        <h2>What the AI knows</h2>
        <p class="summary muted">
          The agent keeps its own notes on this book in
          <code>{{ overview?.folder ?? `${machineName}/agent` }}</code>, and reads them back at
          the start of every session. This is that folder: read what it has written, and correct
          it where it is wrong. Below it is what the server tells the agent, so you can see both
          halves of what it is working from.
        </p>
      </div>

      <!--
        Only when there is nothing to show. In the ordinary case the editor and
        the tools list each have their own Reload, and a third one up here would
        be the only one that could throw away what somebody is typing.
      -->
      <div v-if="!overview" class="header-tools">
        <sl-button size="small" :loading="loading" @click="reload">
          <sl-icon slot="prefix" name="arrow-clockwise"></sl-icon>
          Reload
        </sl-button>
      </div>
    </header>

    <p v-if="error" class="error-message">{{ error }}</p>

    <template v-if="overview">
      <NotesEditor
          :url="notesUrl"
          :initial="overview.notes"
          :path="`${machineName}/agent/NOTES.md`"
          hint="Nothing here yet. This is where the AI writes down what it has worked out
                about this book — how the pages are named, which column to read first, where the
                footnotes sit. You can start it yourself, and it will read what you write."
          :template="`# ${projectName}\n\n`"
      />

      <ToolsList
          :machine-name="machineName"
          :folder="`${machineName}/agent/tools`"
          :listing="overview.tools"
          @reload="reloadTools"
      />

      <ServerGuide />

      <p class="muted footnote">
        What holds for every book on this machine goes in <code>CLAUDE.md</code> beside the
        projects, which is on the
        <RouterLink to="/projects">projects page</RouterLink>.
      </p>
    </template>

    <p v-else-if="loading" class="muted">Loading…</p>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import { useHead } from '@unhead/vue';
import NotesEditor from './agent/NotesEditor.vue';
import ServerGuide from './agent/ServerGuide.vue';
import ToolsList from './agent/ToolsList.vue';
import { loadAgentOverview, loadAgentTools } from '../composables/useAgentFiles';
import type { AgentOverview } from '../types/agent';

/**
 * The project's Agent page: `agent/NOTES.md` and `agent/tools/`.
 *
 * Notes and tools arrive in one request, because the page says nothing useful
 * with half of them. After that the editor owns the notes and this page only
 * refetches the tool listing, so a reload down here never throws away what
 * somebody is typing up there.
 *
 * `ServerGuide` loads itself. It shows what the server tells every agent, which
 * is the same for every book and is not a file anybody here can edit, so it
 * belongs neither in that request nor behind this page's error state.
 */
const props = defineProps<{ machineName: string; projectName: string }>();

useHead({ title: computed(() => `Agent — ${props.projectName}`) });

const overview = ref<AgentOverview | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);

const notesUrl = computed(() => `/api/projects/${props.machineName}/agent/notes`);

async function reload(): Promise<void> {
  loading.value = true;
  try {
    overview.value = await loadAgentOverview(props.machineName);
    error.value = null;
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e);
  } finally {
    loading.value = false;
  }
}

async function reloadTools(): Promise<void> {
  if (!overview.value) return;
  try {
    const tools = await loadAgentTools(props.machineName);
    overview.value = { ...overview.value, tools };
    error.value = null;
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e);
  }
}

onMounted(() => void reload());

watch(() => props.machineName, () => void reload());
</script>

<style scoped>
.agent-page {
  flex: 1 1 auto;
  min-height: 0;
  width: 100%;
  max-width: 64rem;
  box-sizing: border-box;
  margin: 0 auto;
  padding: 2rem 1rem;
  overflow-y: auto;
  display: grid;
  gap: 1.5rem;
  align-content: start;
}

.page-header {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
}

.page-header h2 {
  margin: 0;
}

.summary {
  margin: 0.25rem 0 0;
  font-size: 0.875rem;
  max-width: 44rem;
  line-height: 1.5;
}

.header-tools {
  display: flex;
  gap: 0.5rem;
}

.footnote {
  margin: 0;
  font-size: 0.8125rem;
}

.error-message {
  margin: 0;
  color: #dc2626;
}

.muted {
  color: var(--color-text-muted);
}
</style>
