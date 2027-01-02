<template>
  <div class="three-column-grid">

    <!-- Left sidebar -->
    <div class="workspace-left-sidebar"
         :class="{ 'sidebar-collapsed': !isLeftSidebarVisible }">
      <slot name="left"/>
    </div>

    <!-- Centre: the workarea's panes, in the order the workspace declared them.
         A screen that asked for a draggable split gets one; every other screen
         keeps the plain flex row underneath. -->
    <sl-split-panel
        v-if="isSplit"
        class="workspace-split-workarea"
        :class="{ 'workspace-split-locked': !bothPanesVisible }"
        :position="splitPosition"
        :disabled="!bothPanesVisible"
        @sl-reposition="rememberPosition"
    >
      <div
          slot="start"
          class="workspace-pane"
          :class="[panes[0].class, { 'workspace-pane-hidden': !isPanelVisible(panes[0].id) }]"
      >
        <slot :name="panes[0].id"/>
      </div>
      <div
          slot="end"
          class="workspace-pane"
          :class="[panes[1].class, { 'workspace-pane-hidden': !isPanelVisible(panes[1].id) }]"
      >
        <slot :name="panes[1].id"/>
      </div>
    </sl-split-panel>

    <div v-else class="workspace-workarea">
      <div
          v-for="pane in panes"
          :key="pane.id"
          class="workspace-pane"
          :class="[pane.class, { 'workspace-pane-hidden': !isPanelVisible(pane.id) }]"
      >
        <slot :name="pane.id"/>
      </div>
    </div>

    <!-- Right sidebar -->
    <div class="workspace-right-sidebar"
         :class="{ 'sidebar-collapsed': !isRightSidebarVisible }">
      <slot name="right"/>
    </div>

  </div>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import type { PanelId, PanelVisibility, WorkspacePane } from '../types';

/**
 * The chrome every workspace screen shares: two collapsing sidebars around a
 * workarea of panes, and the CSS that goes with them.
 *
 * Deliberately dumb. It holds no page, no section and no selection -- a
 * workspace built on it owns all of that, and fills the `left`, `right` and
 * per-pane slots itself. What is shared here is the layout and the folding, not
 * the state, which is why two workspaces as different as
 * [`PageWorkspace`](./PageWorkspace.vue) and
 * [`StructureWorkspace`](./StructureWorkspace.vue) can both sit on it.
 *
 * The workarea is a list rather than a fixed pair of slots: a pane is named for
 * what it holds (`page-canvas`, `section-editor`), never for where it sits, and
 * a third pane costs a line in `panes`. Each pane's own look -- how wide it
 * starts, whether it scrolls -- stays with the workspace that declared it, via
 * `class`; the shell contributes only the folding and the rule between panes.
 */
const props = defineProps<{
  /**
   * The panel visibility map this screen persists. Every pane id and every id
   * in `leftPanels`/`rightPanels` is looked up here.
   *
   * Null while a screen has not registered its panels yet, which reads as
   * "nothing visible" rather than as an error -- the nav bar's panel menu is
   * driven by the same map and would otherwise have to special-case the gap.
   */
  panels: PanelVisibility | null;
  /** The workarea's panes, left to right. */
  panes: WorkspacePane[];
  /**
   * The panels that live in the left sidebar, and in the right. The shell folds
   * a sidebar shut when none of its panels is open, so it has to be told which
   * ones are its -- the panes in between are nobody's sidebar.
   */
  leftPanels: PanelId[];
  rightPanels: PanelId[];
  /**
   * The localStorage key for a draggable divider between the two panes, and so
   * also the request for one: given, and with exactly two panes, the workarea
   * becomes an `sl-split-panel`.
   *
   * Opt-in rather than the rule, because a split only makes sense where both
   * panes are columns of the same job. The screens that leave it off keep the
   * flex row they had, which is why adding this changed nothing in Folios.
   */
  splitKey?: string;
  /** Where that divider starts, as a percentage of the workarea. */
  splitDefault?: number;
}>();

const isPanelVisible = (panelId: PanelId) => {
  return props.panels ? props.panels[panelId] : false;
};

const isLeftSidebarVisible = computed(() => props.leftPanels.some(isPanelVisible));
const isRightSidebarVisible = computed(() => props.rightPanels.some(isPanelVisible));

// ── The split workarea ───────────────────────────────────────────────

const isSplit = computed(() => !!props.splitKey && props.panes.length === 2);

const bothPanesVisible = computed(
    () => isSplit.value && props.panes.every(pane => isPanelVisible(pane.id)),
);

const storedPosition = ref(readPosition());

function readPosition(): number {
  const fallback = props.splitDefault ?? 50;
  if (!props.splitKey) return fallback;
  const stored = Number(localStorage.getItem(props.splitKey));
  // Written by this component alone, but storage is shared and editable, so a
  // value outside the panel's own range is treated as absent.
  return Number.isFinite(stored) && stored > 0 && stored < 100 ? stored : fallback;
}

/**
 * Where the divider sits.
 *
 * A pane folded away from the panel menu drives it to the edge instead of
 * taking the dragged position with it, so folding the editor gives the table
 * the whole workarea and unfolding it restores the split the operator chose.
 */
const splitPosition = computed(() => {
  if (!isSplit.value || bothPanesVisible.value) return storedPosition.value;
  return isPanelVisible(props.panes[0].id) ? 100 : 0;
});

function rememberPosition(event: Event) {
  // The edge positions above are a fold, not a choice: recording them would
  // lose the operator's split the moment a pane is folded.
  if (!bothPanesVisible.value) return;
  const position = (event.target as { position?: number }).position;
  if (typeof position !== 'number') return;
  storedPosition.value = position;
  if (props.splitKey) localStorage.setItem(props.splitKey, String(position));
}
</script>

<style>

.three-column-grid {
  flex: 1 1 auto;
  min-height: 0;
  height: 100%;
  display: flex;
  overflow: hidden;
}

/* Sidebars — vertical flex columns */

.workspace-left-sidebar {
  flex: 0 0 14rem;
  min-height: 0;
  max-height: 100%;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--color-border, #dee2e6);
}

.workspace-right-sidebar {
  flex: 0 0 20rem;
  min-height: 0;
  max-height: 100%;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

/* A section of a sidebar: a scrolling pane under its lead. A workspace that
   wants one pane to take more of the height than another overrides `flex` on
   its own class, as PageWorkspace does for the page list. */
.workspace-sidebar-pane {
  flex: 1 1 0;
  min-height: 0;
  overflow-y: auto;
}

/* Workarea */

.workspace-workarea {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  max-height: 100%;
  display: flex;
  overflow: hidden;
  border-right: 1px solid var(--color-border, #dee2e6);
}

/* The split workarea. `display` is left to the component -- it lays its own
   panes out in a grid, and a `display: flex` from here would beat its `:host`
   rule and flatten it. */
.workspace-split-workarea {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  max-height: 100%;
  overflow: hidden;
  border-right: 1px solid var(--color-border, #dee2e6);
  --divider-width: 7px;
}

/* One pane folded away: the divider would otherwise sit at the edge inviting a
   drag that the fold immediately undoes. */
.workspace-split-workarea.workspace-split-locked {
  --divider-width: 0px;
}

/* The divider is the rule between the panes here, so the panes' own border
   would double it. */
.workspace-split-workarea .workspace-pane + .workspace-pane {
  border-left: none;
}

.workspace-split-workarea::part(divider) {
  background: var(--color-border, #dee2e6);
}

.workspace-split-workarea::part(divider):hover {
  background: var(--sl-color-primary-400);
}

.workspace-pane {
  flex: 1 1 0;
  min-width: 0;
  min-height: 0;
  max-height: 100%;
  overflow: hidden;
  transition: flex-basis 160ms ease,
  width 160ms ease,
  border-color 160ms ease;
}

/* The rule between panes, which belongs to the gap rather than to either pane:
   written on every pane but the first, so it survives any number of them and
   never leaves a stray edge when the first one folds away. */
.workspace-pane + .workspace-pane {
  border-left: 1px solid var(--color-border, #dee2e6);
}

/* Folded shut: a pane keeps its place in the flex row at zero width, so the
   transition has something to animate and the content does not reflow twice.

   Written at two-class specificity, with the sidebars' containers spelled out,
   so it beats the pane classes a workspace adds for itself. Those land on one
   class too, and which of the two stylesheets the bundler emits last would
   otherwise decide the fold -- which is exactly what silenced the workarea
   toggles when this rule moved out of PageWorkspace. */
.workspace-pane.workspace-pane-hidden {
  flex: 0 0 0;
  width: 0;
  min-width: 0;
  border-color: transparent;
  overflow: hidden;
}

/* A sidebar stacks its panes, so one folded there has to give up its height
   instead: left on its own `flex`, it would keep its share of the column and
   squeeze whatever panel is still open into what was left over. */
.workspace-left-sidebar .workspace-pane-hidden,
.workspace-right-sidebar .workspace-pane-hidden {
  flex: 0 0 0;
  height: 0;
  min-height: 0;
  border-color: transparent;
  overflow: hidden;
}

/* Sidebar leads — the label strip above a panel, with its buttons */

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

.sidebar-lead-info {
  font-weight: 300;
  font-size: 0.7rem;
  color: var(--color-text-muted, #6c757d);
}

.sidebar-content {
  padding: 0.75rem;
  font-size: 0.875rem;
  color: var(--color-text-muted, #6c757d);
}

/* Tools panels — the blocks of controls and prose a right sidebar is built
   from. Here rather than in one workspace's scoped styles because three
   screens now build the same panel out of them, and a scoped rule reaches only
   the component that declared it: Compile mode's tool blocks were drawing
   unstyled for exactly that reason. */

.workspace-tools-pane {
  flex: 1 1 0;
  min-height: 0;
  max-height: 100%;
  overflow-y: auto;
}

.tool-block {
  border-top: 1px solid var(--color-border, #dee2e6);
  padding-top: 0.6rem;
  margin-top: 0.6rem;
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.tool-title {
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--color-text-muted, #6c757d);
}

.tool-note {
  font-size: 0.72rem;
  line-height: 1.35;
  color: var(--color-text-muted, #6c757d);
  margin: 0;
}

/* A sidebar folded to its leads alone: the labels turn on their side and the
   buttons stack under them, so a panel's own controls stay reachable. */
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

/* Info panels — the read-out blocks a tools panel is built from */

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
