/**
 * Every panel any workspace can fold open or shut.
 *
 * A runtime array rather than a bare union, because the panel map has to be
 * filled in for ids a screen never mentions: a mode names only the panels it
 * owns, and `usePersistentPanels` closes the rest. Deriving `PanelId` from the
 * array is what keeps the two from drifting apart.
 */
export const PANEL_IDS = [
    'page-list',
    'section-structure',
    'work-items',

    'page-strips',
    'page-canvas',

    'section-table',
    'section-editor',
    'compiled-section',
    'export-spine',

    'tools',
    'ocr-structure',
    'structural-tree',
] as const;

export type PanelId = typeof PANEL_IDS[number];

export type PanelVisibility = Record<PanelId, boolean>;

/**
 * One pane of a workspace's central workarea.
 *
 * `id` is both the slot the workspace fills and the panel whose visibility
 * folds the pane away, so a pane is named for what it holds rather than for
 * where it sits: `page-canvas`, not `area2`. `class` carries whatever the pane
 * looks like inside -- its share of the width, whether it scrolls -- which
 * stays the business of the workspace that declared it rather than of
 * `WorkspaceShell`.
 */
export interface WorkspacePane {
    id: PanelId;
    class?: string;
}
