<template>
  <header class="vue-header">
    <nav>
      <div class="nav-start">
        <RouterLink to="/projects" class="nav-link">
          <sl-icon src="/icons/aethergraph-small.svg" label="Home" class="nav-brand-icon"></sl-icon>
        </RouterLink>

        <div class="project-info">
          <div v-if="hasProject" class="project-name">{{ projectName }}</div>
          <div v-if="hasProject" class="project-machine-name">{{ machineName }}</div>
        </div>

        <template v-if="hasProject">
          <div class="nav-group">
            <RouterLink
                :to="{ name: 'project-setup', params: { machineName } }"
                class="nav-link"
                :class="{ active: isProjectRoute }"
            >
              <sl-icon src="/icons/overview.svg" label="Overview" class="nav-icon"></sl-icon>
              <span class="nav-label">Overview</span>
              <span
                  v-if="openWorkItems > 0"
                  class="nav-badge"
                  :title="`${openWorkItems} work item(s) to do`"
              >{{ openWorkItems }}</span>
            </RouterLink>
            <Transition name="subsection">
              <div v-if="isProjectRoute" class="subpage-links">
                <RouterLink
                    :to="{ name: 'project-setup', params: { machineName } }"
                    class="subpage-link"
                >
                  Setup
                </RouterLink>
                <RouterLink
                    :to="{ name: 'project-work', params: { machineName } }"
                    class="subpage-link"
                >
                  Work
                  <span v-if="openWorkItems > 0" class="subpage-count">{{ openWorkItems }}</span>
                </RouterLink>
                <RouterLink
                    :to="{ name: 'project-agent', params: { machineName } }"
                    class="subpage-link"
                >
                  Agent
                </RouterLink>
              </div>
            </Transition>
          </div>

          <div class="nav-group">
            <RouterLink
                :to="{ name: 'ingestor-assemble', params: { machineName, page: currentPageParam } }"
                class="nav-link"
                :class="{ active: isIngestorRoute }"
            >
              <sl-icon src="/icons/ingestor.svg" label="Ingestor" class="nav-icon"></sl-icon>
              <span class="nav-label">Ingestor</span>
            </RouterLink>
            <Transition name="subsection">
              <div v-if="isIngestorRoute" class="subpage-links">
                <RouterLink
                    :to="{ name: 'ingestor-assemble', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Assemble
                </RouterLink>
                <RouterLink
                    :to="{ name: 'ingestor-process', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Process
                </RouterLink>
              </div>
            </Transition>
          </div>

          <div class="nav-group">
            <RouterLink
                :to="{ name: 'folios-crop', params: { machineName, page: currentPageParam } }"
                class="nav-link"
                :class="{ active: isFoliosRoute }"
            >
              <sl-icon src="/icons/folios.svg" label="Folios" class="nav-icon"></sl-icon>
              <span class="nav-label">Folios</span>
            </RouterLink>
            <Transition name="subsection">
              <div v-if="isFoliosRoute" class="subpage-links">
                <RouterLink
                    :to="{ name: 'folios-crop', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Crop
                </RouterLink>
                <RouterLink
                    :to="{ name: 'folios-hint', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Hint
                </RouterLink>
                <RouterLink
                    :to="{ name: 'folios-recognise', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Recognise
                </RouterLink>
                <RouterLink
                    :to="{ name: 'folios-assist', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Assist
                </RouterLink>
                <RouterLink
                    :to="{ name: 'folios-edit', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Edit
                </RouterLink>
                <RouterLink
                    :to="{ name: 'folios-bridge', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Bridge
                </RouterLink>
              </div>
            </Transition>
          </div>

          <div class="nav-group">
            <RouterLink
                :to="{ name: 'codex-structure', params: { machineName } }"
                class="nav-link"
                :class="{ active: isCodexRoute }"
            >
              <sl-icon src="/icons/codex.svg" label="Codex" class="nav-icon"></sl-icon>
              <span class="nav-label">Codex</span>
            </RouterLink>
            <Transition name="subsection">
              <div v-if="isCodexRoute" class="subpage-links">
                <RouterLink
                    :to="{ name: 'codex-structure', params: { machineName } }"
                    class="subpage-link"
                >
                  Structure
                </RouterLink>
                <RouterLink
                    :to="{ name: 'codex-edit', params: { machineName, page: currentPageParam } }"
                    class="subpage-link"
                >
                  Edit
                </RouterLink>
                <RouterLink
                    :to="{ name: 'codex-compile', params: { machineName } }"
                    class="subpage-link"
                >
                  Compile
                </RouterLink>
              </div>
            </Transition>
          </div>

          <div class="nav-group">
            <RouterLink
                :to="{ name: 'bindery-export', params: { machineName } }"
                class="nav-link"
                :class="{ active: isBinderyRoute }"
            >
              <sl-icon src="/icons/bindery.svg" label="Bindery" class="nav-icon"></sl-icon>
              <span class="nav-label">Bindery</span>
            </RouterLink>
            <Transition name="subsection">
              <div v-if="isBinderyRoute" class="subpage-links">
                <RouterLink
                    :to="{ name: 'bindery-export', params: { machineName } }"
                    class="subpage-link"
                >
                  Export
                </RouterLink>
              </div>
            </Transition>
          </div>
        </template>

        <template v-else>
          <div class="nav-link disabled">
            <sl-icon src="/icons/overview.svg" label="Overview" class="nav-icon"></sl-icon>
            <span class="nav-label">Overview</span>
          </div>
          <div class="nav-link disabled">
            <sl-icon src="/icons/ingestor.svg" label="Ingestor" class="nav-icon"></sl-icon>
            <span class="nav-label">Ingestor</span>
          </div>
          <div class="nav-link disabled">
            <sl-icon src="/icons/folios.svg" label="Folios" class="nav-icon"></sl-icon>
            <span class="nav-label">Folios</span>
          </div>
          <div class="nav-link disabled">
            <sl-icon src="/icons/codex.svg" label="Codex" class="nav-icon"></sl-icon>
            <span class="nav-label">Codex</span>
          </div>
          <div class="nav-link disabled">
            <sl-icon src="/icons/bindery.svg" label="Bindery" class="nav-icon"></sl-icon>
            <span class="nav-label">Bindery</span>
          </div>
        </template>
      </div>

      <div class="nav-mid-title-portal"></div>

      <div v-if="isAgentDriving" class="agent-banner" role="status" aria-live="polite">
        <sl-icon name="robot" class="agent-banner-icon"></sl-icon>
        <span class="agent-banner-text">
          AI is driving
          <small v-if="focus">{{ focus.mode }} &middot; {{ focus.page }}</small>
        </span>
        <sl-button size="small" variant="default" @click="releaseControl">
          Take back control
        </sl-button>
      </div>

      <div class="nav-end-tools-portal">
        <div v-if="panels" class="panel-toggle-group">
          <sl-icon-button
              name="list"
              label="Toggle page selector"
              :class="{ active: panels['page-list'] }"
              @click="emit('togglePanel', 'page-list')"
          />
          <sl-icon-button
              name="list-nested"
              label="Toggle sections"
              :class="{ active: panels['section-structure'] }"
              @click="emit('togglePanel', 'section-structure')"
          />
          <sl-icon-button
              name="check2-square"
              :label="openWorkItems ? `Toggle work items (${openWorkItems} to do)` : 'Toggle work items'"
              :class="{ active: panels['work-items'], 'has-work': openWorkItems > 0 }"
              @click="emit('togglePanel', 'work-items')"
          />

          <span class="nav-separator" aria-hidden="true"></span>

          <sl-icon-button
              name="grid"
              label="Toggle page icons"
              :class="{ active: panels['page-strips'] }"
              @click="emit('togglePanel', 'page-strips')"
          />
          <sl-icon-button
              name="file-earmark-image"
              label="Toggle page preview"
              :class="{ active: panels['page-canvas'] }"
              @click="emit('togglePanel', 'page-canvas')"
          />

          <span class="nav-separator" aria-hidden="true"></span>

          <sl-icon-button
              name="wrench-adjustable"
              label="Toggle tools"
              :class="{ active: panels['tools'] }"
              @click="emit('togglePanel', 'tools')"
          />
          <sl-icon-button
              name="columns-gap"
              label="Toggle hOCR outline"
              :class="{ active: panels['ocr-structure'] }"
              @click="emit('togglePanel', 'ocr-structure')"
          />
        </div>
      </div>

      <div class="nav-end">
        <RouterLink to="/settings" class="nav-link">
          <sl-icon name="gear" label="Settings"></sl-icon>
        </RouterLink>

        <sl-dropdown
            class="nav-dropdown"
            @sl-select="(e: Event) => setTheme((e as CustomEvent).detail.item.value)"
        >
          <sl-icon-button slot="trigger" :name="themeIcon" label="Theme"></sl-icon-button>
          <sl-menu>
            <sl-menu-item value="light">
              <sl-icon slot="prefix" name="sun"></sl-icon>
              Light
            </sl-menu-item>
            <sl-menu-item value="system">
              <sl-icon slot="prefix" name="circle-half"></sl-icon>
              System
            </sl-menu-item>
            <sl-menu-item value="dark">
              <sl-icon slot="prefix" name="moon"></sl-icon>
              Dark
            </sl-menu-item>
          </sl-menu>
        </sl-dropdown>
      </div>
    </nav>
  </header>
</template>

<script setup lang="ts">
import {ref, computed, onMounted, onUnmounted} from 'vue';
import {RouterLink, useRoute} from 'vue-router';
import type {PanelVisibility, PanelId} from '../types';
import {useAgentFocusContext} from '../composables/useAgentFocus';

const props = defineProps<{
  machineName: string;
  projectName: string;
  panels: PanelVisibility | null;
  /** Work items still to do on this project, for the Overview badge. */
  openWorkItems?: number;
}>();

const emit = defineEmits<{
  togglePanel: [panelId: PanelId];
}>();

const route = useRoute();

// Make it unmistakable when an agent, rather than the user, is moving the view.
const {focus, isAgentDriving, release} = useAgentFocusContext();

function releaseControl() {
  void release();
}

const hasProject = computed(() => props.machineName.length > 0);
const openWorkItems = computed(() => props.openWorkItems ?? 0);
const currentPageParam = computed(() => route.params.page ? String(route.params.page) : undefined);
const isProjectRoute = computed(() => {
  return typeof route.name === 'string' && route.name.startsWith('project-');
});
const isIngestorRoute = computed(() => {
  return typeof route.name === 'string' && route.name.startsWith('ingestor-');
});
const isFoliosRoute = computed(() => {
  return typeof route.name === 'string' && route.name.startsWith('folios-');
});
const isCodexRoute = computed(() => {
  return typeof route.name === 'string' && route.name.startsWith('codex-');
});
const isBinderyRoute = computed(() => {
  return typeof route.name === 'string' && route.name.startsWith('bindery-');
});

const ICONS: Record<string, string> = {light: 'sun', system: 'circle-half', dark: 'moon'};

const themeMode = ref(localStorage.getItem('theme') || 'system');
const themeIcon = computed(() => ICONS[themeMode.value] ?? 'circle-half');

function setTheme(mode: string) {
  const dark = mode === 'dark' || (mode === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.setAttribute('data-theme', dark ? 'dark' : 'light');
  document.documentElement.classList.toggle('sl-theme-dark', dark);
  themeMode.value = mode;
  localStorage.setItem('theme', mode);
}

function onSystemThemeChange() {
  if (themeMode.value === 'system') setTheme('system');
}

const mql = window.matchMedia('(prefers-color-scheme: dark)');

onMounted(() => {
  setTheme(themeMode.value);
  mql.addEventListener('change', onSystemThemeChange);
});

onUnmounted(() => {
  mql.removeEventListener('change', onSystemThemeChange);
});
</script>

<style scoped>
.vue-header {
  height: 56px;
  background: var(--color-surface, #ffffff);
  border-bottom: 1px solid var(--color-border, #dee2e6);
  flex-shrink: 0;
}

nav {
  display: flex;
  align-items: stretch;
  justify-content: space-between;
  padding: 0 1rem;
  height: 100%;
}

.nav-start,
.nav-end {
  display: flex;
  align-items: stretch;
  gap: 0.4rem;
}

.nav-group {
  display: flex;
  align-items: stretch;
  gap: 0.3rem;
}

.nav-link {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0 0.4rem;
  height: 100%;
  position: relative;
  border-radius: 6px;
  color: var(--color-text-muted);
  text-decoration: none;
  transition: all 0.2s ease;
  cursor: pointer;
  border: 1px solid transparent;
}

.nav-link:hover {
  color: var(--color-text);
}

.nav-link.active,
.nav-link.router-link-active {
  color: var(--color-accent);
}

.nav-link.disabled {
  opacity: 0.4;
  cursor: not-allowed;
  pointer-events: none;
}

.nav-icon {
  font-size: 34px;
  color: inherit;
}

.nav-label {
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  background-color: var(--color-bg);
  padding: 2px 6px;
  font-size: 10px;
  text-transform: uppercase;
  font-weight: 600;
  line-height: 1;
  z-index: 1;
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.2s ease;
  white-space: nowrap;
}

.nav-link:hover .nav-label,
.nav-link.active .nav-label,
.nav-link.router-link-active .nav-label {
  opacity: 1;
}

.subpage-links {
  display: flex;
  align-items: center;
  gap: 0.1rem;
  padding-left: 0.4rem;
  margin-left: 0.1rem;
  border-left: 1px solid var(--color-border);
}

.subpage-link {
  font-size: 13px;
  color: var(--color-text-muted);
  text-decoration: none;
  padding: 0.2rem 0.4rem;
  border-radius: 4px;
  transition: all 0.2s ease;
  white-space: nowrap;
}

.subpage-link:hover {
  background-color: var(--color-bg-muted);
  color: var(--color-text);
}

.subpage-link.router-link-active {
  color: var(--color-accent);
  font-weight: 600;
}

/* How many work items are waiting, wherever in the project the user is. */
.nav-badge {
  position: absolute;
  top: 6px;
  right: 0;
  min-width: 14px;
  padding: 0 3px;
  border-radius: 999px;
  background: var(--color-accent, #0d6efd);
  color: #fff;
  font-size: 9px;
  font-weight: 700;
  line-height: 14px;
  text-align: center;
}

.subpage-count {
  display: inline-block;
  margin-left: 0.2rem;
  padding: 0 4px;
  border-radius: 999px;
  background: var(--color-bg-muted);
  font-size: 11px;
  font-weight: 600;
}

.nav-brand-icon {
  font-size: 36px;
  color: inherit;
}

.nav-link sl-icon {
  color: inherit;
}

.nav-dropdown {
  display: flex;
  align-items: center;
  height: 100%;
}

.nav-dropdown sl-icon-button {
  display: flex;
  align-items: center;
}

.nav-mid-title-portal {
  flex: 1;
  display: flex;
  justify-content: center;
  min-width: 0;
}

/* Deliberately loud: the user must be able to tell at a glance that an agent is
   steering the view. Revisit the styling once the workflow settles. */
.agent-banner {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  align-self: center;
  margin-right: 1rem;
  padding: 0.25rem 0.5rem 0.25rem 0.75rem;
  border-radius: 999px;
  background: var(--color-accent, #0d6efd);
  color: #fff;
  white-space: nowrap;
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--color-accent, #0d6efd) 25%, transparent);
  animation: agent-pulse 2s ease-in-out infinite;
}

@keyframes agent-pulse {
  0%, 100% {
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--color-accent, #0d6efd) 25%, transparent);
  }
  50% {
    box-shadow: 0 0 0 7px color-mix(in srgb, var(--color-accent, #0d6efd) 8%, transparent);
  }
}

@media (prefers-reduced-motion: reduce) {
  .agent-banner {
    animation: none;
  }
}

.agent-banner-icon {
  font-size: 20px;
  flex-shrink: 0;
}

.agent-banner-text {
  display: flex;
  flex-direction: column;
  line-height: 1.1;
  font-size: 13px;
  font-weight: 600;
}

.agent-banner-text small {
  font-size: 10px;
  font-weight: 400;
  opacity: 0.85;
  text-transform: uppercase;
}

.nav-end-tools-portal {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-right: 1rem;
}

.panel-toggle-group {
  display: flex;
  align-items: center;
  gap: 0.25rem;
  background: var(--color-bg-muted);
  padding: 2px;
  border-radius: 8px;
}

.nav-separator {
  width: 1px;
  height: 20px;
  background: var(--color-border);
  margin: 0 4px;
}

.project-info {
  display: flex;
  flex-direction: column;
  justify-content: center;
  align-items: flex-start;
  gap: 0.2rem;
  width: 8rem;
  overflow: hidden;
  height: 100%;
  padding: 0 0.5rem;
  white-space: nowrap;
}

.project-name {
  margin: 0;
  font-size: 1rem;
  font-weight: 400;
  color: var(--color-text-muted);
}

.project-machine-name {
  margin: 0;
  font-size: 0.8rem;
  color: var(--color-text-dimmed);
}

sl-icon-button::part(base) {
  transition: all 0.2s ease;
}

sl-icon-button.active::part(base) {
  background: var(--color-bg-selected);
  color: var(--color-accent);
}

/* Work left to do is worth seeing with the panel shut, which is how it will
   normally sit -- but it is a hint, not a badge: the count is on the Overview
   link and inside the panel. */
sl-icon-button.has-work::part(base) {
  color: var(--sl-color-primary-600);
}


/* Animation for subsections expansion */
.subsection-enter-active,
.subsection-leave-active {
  transition: all 0.3s ease-in-out;
  overflow: hidden;
  white-space: nowrap;
}

.subsection-enter-from,
.subsection-leave-to {
  max-width: 0;
  opacity: 0;
  margin-left: -0.5rem; /* Offsets the flex gap during transition */
}

.subsection-enter-to,
.subsection-leave-from {
  max-width: 500px; /* Large enough to accommodate all buttons */
  opacity: 1;
  margin-left: 0;
}
</style>
