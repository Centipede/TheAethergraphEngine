<template>
  <WorkspaceShell
      :panels="panels"
      :panes="PANES"
      :left-panels="LEFT_PANELS"
      :right-panels="RIGHT_PANELS"
      split-key="split.codex-structure"
      :split-default="60"
  >

    <template #left>
      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('section-structure')">Outline</div>
        <div style="flex: 1"></div>
        <sl-icon-button
            name="arrow-clockwise"
            label="Reload structure"
            :disabled="structure.loading.value"
            :class="{ 'icon-spinning': structure.loading.value }"
            @click="structure.load()"
        ></sl-icon-button>
      </div>
      <div
          class="workspace-sidebar-pane structure-outline-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('section-structure') }"
      >
        <StructureOutline
            ref="outlineRef"
            :structure="structure.view.value?.structure ?? EMPTY_STRUCTURE"
            :pages="pages"
            selectable
            @selection-change="selectedHeadlines = $event"
        />
      </div>

      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('work-items')">
          Work ({{ workItemsPanelRef?.count ?? 0 }})
        </div>
      </div>
      <div
          class="workspace-sidebar-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('work-items') }"
      >
        <WorkItemsPanel
            ref="workItemsPanelRef"
            :machine-name="machineName"
            :pages="pages"
            :current-page-index="null"
        />
      </div>
    </template>

    <template #section-table>
      <SectionTable
          :rows="visibleRows"
          :selected="selectedPaths"
          :current-path="currentPath"
          :collapsed="collapsed"
          :problems-for="structure.problemsFor.value"
          @row-click="handleRowClick"
          @toggle-fold="toggleFold"
      />
    </template>

    <template #section-editor>
      <!-- Wrapped so that the Tab key can tell where the keyboard is: a
           keydown from inside a Shoelace field reports the field's host
           element, which this div contains. -->
      <div ref="editorPaneRef" class="section-editor-host">
        <SectionEditor
            :rows="editedRows"
            :problems="editedProblems"
            :saving="structure.loading.value"
            @save="saveSections"
        />
      </div>
    </template>

    <template #right>
      <div class="sidebar-lead">
        <div class="sidebar-lead-label" @click="togglePanel('tools')">Tools</div>
      </div>
      <div
          class="workspace-tools-pane"
          :class="{ 'workspace-pane-hidden': !isPanelVisible('tools') }"
      >
        <div class="sidebar-content">

          <div class="info-panel">
            <div class="info-row">
              <span class="info-label">Selected</span>
              <span class="info-value">{{ selectionSummary }}</span>
            </div>
            <div class="info-row">
              <span class="info-label">Problems</span>
              <span class="info-value">{{ structure.problems.value.length }}</span>
            </div>
          </div>

          <!-- Headlines into sections. Two selections meet here: the section
               picked in the table says where, the headings picked in the
               outline say what. Nothing about this is automatic -- which
               heading becomes a section, and where it then hangs, is the
               editorial decision the whole screen exists to let someone
               make. -->
          <div class="tool-block">
            <div class="tool-title">Headings picked</div>

            <p v-if="!selectedHeadlines.length" class="tool-note">
              None. Click a heading in the outline on the left; shift-click for
              a run of them, ⌘-click to add one at a time. Narrow the list with
              the level chips first and a run takes only that level.
            </p>

            <template v-else>
              <div class="info-panel">
                <div class="info-row">
                  <span class="info-label">Picked</span>
                  <span class="info-value">{{ headlineSummary }}</span>
                </div>
              </div>

              <!-- The bulk path first: it is what a book of four hundred
                   headings needs, and placing them by hand is the exception
                   rather than the other way round. -->
              <div class="tool-actions">
                <sl-button
                    size="small"
                    variant="primary"
                    :disabled="structure.loading.value"
                    @click="organisePicked(false)"
                >Organise under the proper sections
                </sl-button>
                <sl-button
                    size="small"
                    :disabled="structure.loading.value"
                    @click="organisePicked(true)"
                >Preview placement
                </sl-button>
              </div>
              <p class="tool-note">
                Each heading is filed under the last heading above it that
                stands at a shallower level, by where it sits in the book — so a
                book that skips levels comes out nested the way it reads. Under
                a section organised into tracks, a heading goes into the track
                its own block sits in. Nothing already a section is touched.
                Preview reports the placement and writes nothing.
              </p>

              <div class="tool-subtitle">Or place them by hand</div>
              <div class="tool-actions">
                <sl-button
                    size="small"
                    :disabled="!currentRow || structure.loading.value"
                    @click="addPickedUnder(currentPath)"
                >Add under this section
                </sl-button>
                <sl-button
                    size="small"
                    :disabled="structure.loading.value"
                    @click="addPickedUnder(null)"
                >Add at root
                </sl-button>
              </div>
              <p v-if="!currentRow" class="tool-note">
                Pick a row in the table to add them underneath it, or add them
                at the root of the book.
              </p>
            </template>
          </div>

          <!-- Add flows: the one tool this screen exists for. -->
          <div class="tool-block">
            <div class="tool-title">Flows</div>

            <p v-if="!structure.flowNames.value.length" class="tool-note">
              This book lists no flow names. Flow names come from the project
              overview and are never free text here, so that a flow means the
              same thing in every chapter.
            </p>

            <template v-else>
              <div class="flow-choices">
                <label v-for="name in structure.flowNames.value" :key="name" class="flow-choice">
                  <input
                      type="checkbox"
                      :value="name"
                      :checked="chosenFlows.has(name)"
                      @change="toggleFlow(name)"
                  />
                  <span>{{ name }}</span>
                  <span v-if="name === structure.defaultFlowName.value" class="row-badge">
                    default
                  </span>
                </label>
              </div>

              <p v-if="!structure.defaultFlowName.value" class="tool-note">
                None of them is marked as the default, so there is no default
                container to assign. Mark one in the project overview first.
              </p>

              <div class="tool-actions">
                <sl-button
                    size="small"
                    variant="primary"
                    :disabled="!canChangeFlows"
                    @click="applyFlows(false)"
                >Add to sections
                </sl-button>
                <sl-button
                    size="small"
                    :disabled="!canChangeFlows"
                    @click="applyFlows(true)"
                >Remove from sections
                </sl-button>
              </div>
            </template>
          </div>

          <!-- Numbering: the sweep that settles most codes, so that the editor
               only has to report what it could not. -->
          <div class="tool-block">
            <div class="tool-title">Number a level</div>
            <sl-select
                size="small"
                :value="numberingLevel"
                @sl-change="numberingLevel = ($event.target as HTMLInputElement).value"
            >
              <sl-option v-for="kind in SECTION_KINDS" :key="kind.kind" :value="kind.kind">
                {{ kind.kind }}
              </sl-option>
            </sl-select>
            <label class="tool-check">
              <input type="checkbox" v-model="numberingReassign"/>
              <span>Renumber codes that are already set</span>
            </label>
            <div class="tool-actions">
              <sl-button size="small" :disabled="structure.loading.value" @click="applyNumbering">
                {{ currentPath ? 'Number under this section' : 'Number the book' }}
              </sl-button>
            </div>
            <p class="tool-note">
              Codes render in the level's own style, which is how IV.4.1 runs
              roman at chapter level and arabic below. Flows are never numbered:
              a flow's code stands for a track, not a position.
            </p>
          </div>

          <div class="tool-block">
            <div class="tool-title">Delete</div>
            <div class="tool-actions">
              <sl-button
                  size="small"
                  variant="danger"
                  :disabled="!selectedPaths.size || structure.loading.value"
                  @click="deletePicked"
              >Delete {{ selectedPaths.size || '' }} selected
              </sl-button>
            </div>
            <p class="tool-note">
              A section that still holds subsections is left alone and reported
              unless you confirm taking them with it. The headings on the pages
              are untouched either way — only the section goes.
            </p>
          </div>

          <div v-if="structure.lastReport.value" class="tool-block">
            <div class="tool-title">
              {{ structure.lastWasPreview.value ? 'Placement preview' : 'Last operation' }}
            </div>
            <p v-if="structure.lastWasPreview.value" class="tool-note">
              Nothing was written. This is what pressing <em>Organise</em> would do.
            </p>
            <div v-if="structure.lastReport.value.changed.length" class="report-list">
              <div v-for="line in structure.lastReport.value.changed" :key="line">{{ line }}</div>
            </div>
            <template v-if="structure.lastReport.value.skipped.length">
              <div class="tool-subtitle">
                {{ structure.lastWasPreview.value ? 'Would be left alone' : 'Left as it was' }}
              </div>
              <div class="report-list report-skipped">
                <div v-for="line in structure.lastReport.value.skipped" :key="line">{{ line }}</div>
              </div>
            </template>
            <p
                v-if="!structure.lastReport.value.changed.length
                  && !structure.lastReport.value.skipped.length"
                class="tool-note"
            >Nothing to do.</p>
          </div>

        </div>
      </div>
    </template>

  </WorkspaceShell>
</template>

<script setup lang="ts">
import { computed, inject, onMounted, onUnmounted, ref, watch } from 'vue';
import WorkspaceShell from './WorkspaceShell.vue';
import SectionTable from './SectionTable.vue';
import SectionEditor from './SectionEditor.vue';
import StructureOutline from './StructureOutline.vue';
import WorkItemsPanel from './WorkItemsPanel.vue';
import { useStructureView } from '../composables/useStructureView';
import { SECTION_KINDS } from '../utils/sectionKinds';
import { isTypingTarget } from '../utils/dom';
import {
  firstChildOf,
  foldablePaths,
  isDescendantOf,
  visibleRows as foldRows,
} from '../utils/sectionTree';
import {
  EMPTY_SELECTION,
  applyGesture,
  gestureOf,
  pruneSelection,
  selectedInOrder,
  type RowSelection,
  type SelectionGesture,
} from '../utils/rowSelection';
import type {
  HeadlineSelection, Page, PageDb, PanelId, PanelVisibility, SectionRow, StructureDb,
  WorkspacePane,
} from '../types';

/**
 * The Codex's workspace: a book's structure tree, rather than its pages.
 *
 * Sits on [`WorkspaceShell`](./WorkspaceShell.vue) exactly as
 * [`PageWorkspace`](./PageWorkspace.vue) does, and shares nothing else with it.
 * That is the point of the split: the chrome -- two folding sidebars around a
 * workarea of panes -- is common, while the session is not. A page workspace
 * synchronises a selection, a current page, the route and the page's hOCR; this
 * one has a tree, a selection of paths and a property editor, and would get
 * nothing from inheriting the other's machinery but fields it has no use for.
 *
 * The page database is loaded all the same, because the outline in the sidebar
 * names the page each headline sits on, and the work queue is per page. It is
 * read here and never written.
 */
const props = defineProps<{
  machineName: string;
  projectName: string;
  panels: PanelVisibility | null;
}>();

const LEFT_PANELS: PanelId[] = ['section-structure', 'work-items'];
const RIGHT_PANELS: PanelId[] = ['tools'];
const PANES: WorkspacePane[] = [
  { id: 'section-table', class: 'workspace-section-table-pane' },
  { id: 'section-editor', class: 'workspace-section-editor-pane' },
];

const EMPTY_STRUCTURE: StructureDb = { sections: [], headlines: [] };

const isPanelVisible = (panelId: PanelId) => props.panels ? props.panels[panelId] : false;
const togglePanel = (panelId: PanelId) => {
  if (props.panels) props.panels[panelId] = !props.panels[panelId];
};

const showError = inject<(msg: string) => void>('showError', (msg: string) => {
  console.error('showError fallback:', msg);
});

const structure = useStructureView(() => props.machineName);
const pages = ref<Page[]>([]);
const workItemsPanelRef = ref<InstanceType<typeof WorkItemsPanel> | null>(null);

// ── Folding ──────────────────────────────────────────────────────────
// Which parents are folded shut, by `path_full`. Deliberately not persisted:
// an organise or a renumber moves paths under it, so a fold restored from a
// previous session would hide a part of the book that nobody folded.

const collapsed = ref<Set<string>>(new Set());

/**
 * The rows on screen: everything a fold hides is gone from this list, and it
 * is the list the table renders, the ranges run over and the arrows walk. One
 * list for all three is what keeps a folded subsection out of a selection the
 * operator cannot see.
 */
const visibleRows = computed(() => foldRows(structure.rows.value, collapsed.value));

/**
 * Fold the given rows, or unfold them, in one pass.
 *
 * Answers whether it did anything: nothing to fold is what lets the arrow keys
 * fall through to walking the tree instead.
 */
function applyFold(paths: Iterable<string>, fold: boolean): boolean {
  const rows = structure.rows.value;
  const folds = foldablePaths(rows, paths, collapsed.value, fold);
  if (!folds.length) return false;

  const next = new Set(collapsed.value);
  for (const path of folds) {
    if (fold) next.add(path);
    else next.delete(path);
  }

  // Folding over the cursor would leave the editor showing a row that is no
  // longer on screen, so the cursor comes up to the outermost row that closed
  // over it -- which is also where the operator is now looking. `folds` is in
  // book order, so the outermost of them is the first that answers to it.
  if (fold && currentPath.value) {
    const cursor = currentPath.value;
    const over = folds.find(path => isDescendantOf(rows, cursor, path));
    if (over) currentPath.value = over;
  }

  collapsed.value = next;
  return true;
}

/** The twisty: one row, whichever way round it is. */
function toggleFold(row: SectionRow) {
  applyFold([row.path_full], !collapsed.value.has(row.path_full));
}


// ── Selection ────────────────────────────────────────────────────────
// Finder's gestures, over `rowSelection`: plain click takes one, cmd/ctrl adds
// or drops one, shift takes the run from the anchor and keeps whatever was
// picked before it. A selection may therefore have holes in it, which is what
// *Add flows* over chapters I, IV and IX asks for.
//
// The selection only ever holds rows that are showing: a fold takes its
// subsections out of it, and a run measured across folded chapters takes those
// chapters and nothing underneath. Wanting the tree between them is a reason
// to unfold first, not something this screen guesses at.

const selection = ref<RowSelection>(EMPTY_SELECTION);
/** The cursor, and the row the properties pane shows. May sit outside the
 *  selection, after a cmd-click that dropped it -- as it does in Finder. */
const currentPath = ref<string | null>(null);

/** The displayed rows' ids, which is what a run is measured over. */
const visiblePaths = computed(() => visibleRows.value.map(r => r.path_full));

const selectedPaths = computed(() => selection.value.selected);

/** The picked sections in book order, which is how an operation is sent. */
const selectedSections = computed(
    () => selectedInOrder(selection.value, visiblePaths.value),
);

function pickRow(path: string, gesture: SelectionGesture) {
  selection.value = applyGesture(selection.value, visiblePaths.value, path, gesture);
  currentPath.value = path;
}

// Whatever a fold hides leaves the selection with it. The tools act on what is
// picked, and a section nobody can see is a section nobody can unpick.
watch(visiblePaths, (paths) => {
  selection.value = pruneSelection(selection.value, new Set(paths));
});

const currentRow = computed<SectionRow | null>(
    () => structure.rows.value.find(r => r.path_full === currentPath.value) ?? null,
);

/**
 * What the properties pane edits: the pick itself, in book order.
 *
 * The pick and not the cursor, so a ⌘-click that drops the cursor's row drops
 * it from the pane too -- the row is no longer picked, and the pane says what a
 * Save would write. The cursor stands in only when nothing is picked at all,
 * which is how the pane has something to show before the first click.
 */
const editedRows = computed<SectionRow[]>(() => {
  const picked = selectedPaths.value;
  if (picked.size) return structure.rows.value.filter(r => picked.has(r.path_full));
  return currentRow.value ? [currentRow.value] : [];
});

/** Every problem on every row the pane is editing, in the pick's own order. */
const editedProblems = computed(
    () => editedRows.value.flatMap(
        row => structure.problemsFor.value.get(row.path_full) ?? [],
    ),
);

const selectionSummary = computed(() => {
  const sections = selectedSections.value;
  if (!sections.length) return 'nothing';
  if (sections.length === 1) return sections[0];
  return `${sections.length} sections`;
});

function handleRowClick(row: SectionRow, event: MouseEvent) {
  pickRow(row.path_full, gestureOf(event));
}

// ── The keyboard ─────────────────────────────────────────────────────
// The table is the screen's object, so the arrows belong to it without anyone
// having to click into it first -- the same document-level handling
// `PageWorkspace` gives the page keys, and with the same guard, so that typing
// a title in the editor never moves the cursor out from under it.

/**
 * How a press moves the selection along with the cursor.
 *
 * `cursor` is cmd/ctrl: the one way to walk a scattered pick without disturbing
 * it, which is the whole reason the desktops have it.
 */
type CursorMove = 'replace' | 'extend' | 'cursor';

function moveTo(index: number, move: CursorMove) {
  const rows = visibleRows.value;
  if (!rows.length) return;
  const path = rows[Math.min(rows.length - 1, Math.max(0, index))].path_full;
  if (move === 'cursor') currentPath.value = path;
  else pickRow(path, move);
}

/** Move the cursor `delta` rows. */
function moveCursor(delta: number, move: CursorMove) {
  const rows = visibleRows.value;
  if (!rows.length) return;
  const at = rows.findIndex(r => r.path_full === currentPath.value);
  // From nowhere, a press lands on the end it came from rather than being
  // ignored: pressing Down on a fresh screen should start at the top.
  moveTo(at < 0 ? (delta > 0 ? 0 : rows.length - 1) : at + delta, move);
}

/** Space: add the cursor row to the pick, or take it out, as cmd-click does. */
function toggleCursorRow() {
  if (currentPath.value) pickRow(currentPath.value, 'toggle');
}

/**
 * The rows the fold keys act on: everything picked, or the cursor row when
 * nothing is.
 *
 * Fold is an operation like the rest of them, so it takes the whole pick --
 * shutting ten chapters is one press, not ten. After a plain click or a plain
 * arrow the pick is the cursor row alone, which is the single-row behaviour
 * unchanged.
 */
function foldKeyTargets(): string[] {
  if (selectedPaths.value.size) return [...selectedPaths.value];
  return currentPath.value ? [currentPath.value] : [];
}

/** Left: shut the picked rows, or leave them for the parent once they are
 *  already shut. */
function collapseOrParent() {
  if (applyFold(foldKeyTargets(), true)) return;
  // Nothing left to shut. One row in hand steps out to its parent; a scatter
  // would have to be thrown away to do the same, so it stays as it is.
  if (selectedPaths.value.size > 1) return;
  const row = currentRow.value;
  if (row?.parent_path_full) pickRow(row.parent_path_full, 'replace');
}

/** Right: open the picked rows, or step into the cursor row once they are
 *  already open. */
function expandOrChild() {
  if (applyFold(foldKeyTargets(), false)) return;
  if (selectedPaths.value.size > 1) return;
  const row = currentRow.value;
  if (!row) return;
  const child = firstChildOf(structure.rows.value, row.path_full);
  if (child) pickRow(child.path_full, 'replace');
}

// ── Tab: table navigation, or the properties ─────────────────────────
// Two keyboards on one screen -- the arrows walk the tree, the fields take
// typing -- so Tab says which has it. Each tells the operator where it is by
// the focus ring: ringed field, the form has it; nothing ringed, the table.

const editorPaneRef = ref<HTMLElement | null>(null);

const isInEditor = (target: EventTarget | null) =>
    target instanceof Node && !!editorPaneRef.value?.contains(target);

function enterEditor(): boolean {
  // Nothing to type into: no row picked, or the pane folded away.
  if (!currentRow.value || !isPanelVisible('section-editor')) return false;
  const field = editorPaneRef.value
      ?.querySelector('sl-input:not([disabled])') as HTMLElement | null;
  if (!field) return false;
  field.focus();
  return true;
}

function leaveEditor() {
  (document.activeElement as HTMLElement | null)?.blur();
}

/**
 * Hand the keyboard to the other side. Answers whether it took it, so that a
 * Tab this screen has no use for -- in the tools panel, say, or with no row
 * picked -- still moves the focus the way the browser would.
 */
function toggleKeyboardHome(target: EventTarget | null): boolean {
  if (isInEditor(target)) {
    leaveEditor();
    return true;
  }
  // Only from the table's own keyboard: a Tab inside the outline or the tools
  // panel is somebody walking those controls, and theirs to keep.
  if (isTypingTarget(target) || (target instanceof Element && target !== document.body)) {
    return false;
  }
  return enterEditor();
}

function onKeyDown(event: KeyboardEvent) {
  // Alt belongs to the window manager, and so does cmd/ctrl except on the two
  // presses the desktops give it here: walking the cursor through a scattered
  // pick, and Space to toggle a row into one.
  if (event.altKey) return;
  const held = event.ctrlKey || event.metaKey;
  if (held && !['ArrowUp', 'ArrowDown', ' ', 'Spacebar'].includes(event.key)) return;

  // Shift wins over cmd when both are down, as it does in a file list.
  const move: CursorMove = event.shiftKey ? 'extend' : held ? 'cursor' : 'replace';

  // Tab is read before the typing guard, because half of its job is to get the
  // keyboard back *out* of a field.
  if (event.key === 'Tab' && !event.shiftKey && toggleKeyboardHome(event.target)) {
    event.preventDefault();
    return;
  }

  if (isTypingTarget(event.target)) {
    // The way out that does not need the pointer, for anyone who reaches for
    // Escape before Tab.
    if (event.key === 'Escape' && isInEditor(event.target)) leaveEditor();
    return;
  }

  switch (event.key) {
    case 'ArrowDown':
      event.preventDefault();
      moveCursor(1, move);
      return;
    case 'ArrowUp':
      event.preventDefault();
      moveCursor(-1, move);
      return;
    case 'PageDown':
      event.preventDefault();
      moveCursor(10, move);
      return;
    case 'PageUp':
      event.preventDefault();
      moveCursor(-10, move);
      return;
    case 'Home':
      event.preventDefault();
      moveTo(0, move);
      return;
    case 'End':
      event.preventDefault();
      moveTo(visibleRows.value.length - 1, move);
      return;
    case ' ':
    case 'Spacebar':
      // Would scroll the pane otherwise, and the pick is the point here.
      event.preventDefault();
      toggleCursorRow();
      return;
    case 'ArrowLeft':
      event.preventDefault();
      collapseOrParent();
      return;
    case 'ArrowRight':
      event.preventDefault();
      expandOrChild();
      return;
  }
}

// A reorganisation moves path_fulls, so a selection held across one can point
// at sections that no longer exist under those names. Drop whatever went.
watch(() => structure.rows.value, (rows) => {
  const live = new Set(rows.map(r => r.path_full));
  selection.value = pruneSelection(selection.value, live);
  if (currentPath.value && !live.has(currentPath.value)) currentPath.value = null;
  // A fold left pointing at a path that went would be invisible and permanent:
  // there is no row left to click to undo it.
  if ([...collapsed.value].some(path => !live.has(path))) {
    collapsed.value = new Set([...collapsed.value].filter(path => live.has(path)));
  }
});

watch(() => structure.error.value, (message) => {
  if (message) showError(message);
});

// ── Tools ────────────────────────────────────────────────────────────

const chosenFlows = ref<Set<string>>(new Set());
const numberingLevel = ref<string>('chapter');
const numberingReassign = ref(false);

function toggleFlow(name: string) {
  const next = new Set(chosenFlows.value);
  if (next.has(name)) next.delete(name);
  else next.add(name);
  chosenFlows.value = next;
}

// The default track has to be in the set: it is where the existing sections
// move, and a parent organised into flows without one cannot be saved. Adding
// it for the operator rather than refusing their press.
watch(() => structure.defaultFlowName.value, (name) => {
  if (name) chosenFlows.value = new Set([...chosenFlows.value, name]);
}, { immediate: true });

const canChangeFlows = computed(() =>
    !structure.loading.value
    && selectedPaths.value.size > 0
    && chosenFlows.value.size > 0
    && !!structure.defaultFlowName.value,
);

async function applyFlows(remove: boolean) {
  // In book order, not the order they were clicked in: the server reports back
  // per section, and a report that runs down the book is the one that reads.
  const sections = selectedSections.value;
  const flowNames = [...chosenFlows.value];

  // Removing a track that still holds sections takes them with it and there is
  // no undo, so the opt-in is a question rather than a checkbox. Answered no,
  // the server leaves such tracks alone and reports them.
  let discard = false;
  if (remove) {
    discard = window.confirm(
        `Remove ${flowNames.join(', ')} from ${sections.length} section(s).\n\n`
        + 'Press OK to discard any sections still inside those tracks — this cannot be '
        + 'undone. Press Cancel to leave tracks that still hold sections alone and have '
        + 'them reported instead.',
    );
  }

  await structure.changeFlows({
    sections,
    flow_names: flowNames,
    remove,
    discard_contents: discard,
  });
}

// ── Headlines ────────────────────────────────────────────────────────

const selectedHeadlines = ref<HeadlineSelection[]>([]);
const outlineRef = ref<InstanceType<typeof StructureOutline> | null>(null);

const headlineSummary = computed(() => {
  const picked = selectedHeadlines.value;
  if (!picked.length) return 'none';
  // Which levels are in the run, so a selection that accidentally spans two
  // tiers is visible before it becomes nine sections.
  const levels = [...new Set(picked.map(h => h.kind ?? 'level not recorded'))];
  return `${picked.length} heading${picked.length === 1 ? '' : 's'} · ${levels.join(', ')}`;
});

async function addPickedUnder(parent: string | null) {
  const headlines = selectedHeadlines.value.map(h => ({
    page: h.page,
    block_id: h.block_id,
  }));
  if (!headlines.length) return;
  if (await structure.addSections({ parent, headlines })) {
    // The run has been dealt with; leaving it picked invites a second press
    // that would only report everything as already a section.
    outlineRef.value?.clearSelection();
  }
}

/**
 * File the picked headings where they belong, or report where that would be.
 *
 * The selection is kept after a preview -- the operator is meant to read the
 * list and then press the other button -- and cleared after a real pass, for
 * the same reason `addPickedUnder` clears it: a second press could only report
 * everything as already a section.
 */
async function organisePicked(preview: boolean) {
  const headlines = selectedHeadlines.value.map(h => ({
    page: h.page,
    block_id: h.block_id,
  }));
  if (!headlines.length) return;
  if (await structure.organise({ headlines, preview }) && !preview) {
    outlineRef.value?.clearSelection();
  }
}

async function deletePicked() {
  const sections = selectedSections.value;
  if (!sections.length) return;

  // Deleting a section takes its whole subtree and there is no undo, so the
  // opt-in is a question rather than a checkbox sitting armed.
  const withSubsections = window.confirm(
      `Delete ${sections.length} section(s).\n\n`
      + 'Press OK to delete any subsections underneath them too — this cannot be undone. '
      + 'Press Cancel to leave sections that still hold subsections alone and have them '
      + 'reported instead.',
  );

  await structure.deleteSections({ sections, with_subsections: withSubsections });
}

async function applyNumbering() {
  await structure.numberLevel({
    level: numberingLevel.value,
    // Scoped to the row under the cursor when there is one: numbering the
    // sections of one chapter is the ordinary case, the whole book the sweep.
    under: currentPath.value ?? undefined,
    reassign: numberingReassign.value,
  });
}

/**
 * Write the pane's typed-in fields to every row it is editing.
 *
 * One request for the whole pick: the tree is validated before it is written,
 * so a shared `path_id` that would collide between siblings is refused entire
 * rather than landing on the rows that came first in the list.
 */
async function saveSections(patch: Record<string, unknown>) {
  const sections = editedRows.value.map(row => row.path_full);
  if (!sections.length) return;
  await structure.changeSections({ sections, ...patch } as never);
}

// ── Loading ──────────────────────────────────────────────────────────

async function loadPages() {
  try {
    const resp = await fetch(`/api/projects/${props.machineName}/pages`);
    if (!resp.ok) return;
    const data = (await resp.json()) as PageDb;
    pages.value = data.pages;
  } catch (e) {
    console.error('Failed to load pages in the Codex:', e);
  }
}

onMounted(() => {
  document.addEventListener('keydown', onKeyDown);
  void structure.load();
  void loadPages();
});

onUnmounted(() => {
  document.removeEventListener('keydown', onKeyDown);
});

defineExpose({ reload: structure.load });
</script>

<style scoped>
.structure-outline-pane {
  flex: 3 1 0;
}

/* Only there to be a boundary for the Tab key, so it must not come between the
   pane and the editor's own full-height scroll. */
.section-editor-host {
  height: 100%;
  min-height: 0;
}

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

.tool-subtitle {
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--color-text-muted, #6c757d);
}

.tool-note {
  font-size: 0.72rem;
  line-height: 1.35;
  color: var(--color-text-muted, #6c757d);
  margin: 0;
}

.flow-choices {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}

.flow-choice,
.tool-check {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.8rem;
  cursor: pointer;
}

.row-badge {
  font-size: 0.6rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  padding: 0 0.25rem;
  border-radius: 0.2rem;
  background: var(--color-bg-muted, #f1f3f5);
  color: var(--color-text-muted, #6c757d);
}

.tool-actions {
  display: flex;
  gap: 0.4rem;
  flex-wrap: wrap;
}

.report-list {
  font-size: 0.72rem;
  line-height: 1.4;
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
}

.report-skipped {
  color: var(--color-text-muted, #6c757d);
}
</style>
