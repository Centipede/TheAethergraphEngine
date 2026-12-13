/**
 * Work items: the AI↔human handover on a book, a page or a section.
 *
 * Mirrors `routes/projects/models.rs` on the server. Stored per project in
 * `metadata/worknotes.json`; see `Documentation/Planning/WorkItems.md`.
 */

/** Who did something. */
export type Worker = 'human' | 'agent';

/** A worker, plus whatever name they go by. `label` is display only. */
export interface Actor {
    by: Worker;
    label: string | null;
}

/** Who an item is waiting on. */
export type Audience = 'human' | 'agent' | 'anyone';

/** What an item is attached to. The ids in {@link WorkTarget} decide what it
 *  actually points at; this is only the level. */
export type WorkScope = 'book' | 'page' | 'section';

export type WorkItemKind =
    | 'message'
    | 'note'
    | 'rescan'
    | 'fix_hocr'
    | 'interpret_word';

export type WorkStatus = 'open' | 'done';

export interface WorkTarget {
    scope: WorkScope;
    /** The page's scan stem (`side-011`), never its printed name. */
    page: string | null;
    /** A section's `path_id`. */
    section: string | null;
    /**
     * hOCR carea, block, line or word ids.
     *
     * These go stale: a merge, a split or a rescan renumbers them. Nothing
     * repairs them and an id that no longer resolves is not an error -- the
     * item's `excerpt` is what carries the meaning once that happens.
     */
    element_ids: string[];
}

/** One line of conversation on an item. The server flattens the author, so
 *  `by` and `label` sit beside `at` and `text`. */
export interface WorkReply {
    by: Worker;
    label: string | null;
    at: string;
    text: string;
}

export interface WorkItem {
    /** Short and stable, e.g. `wi-11`. Never reused. */
    id: string;
    kind: WorkItemKind;
    status: WorkStatus;
    target: WorkTarget;
    title: string;
    body: string | null;
    /** What the text said when the item was written. */
    excerpt: string | null;
    author: Actor;
    audience: Audience;
    /** RFC 3339, UTC. */
    created_at: string;
    updated_at: string;
    closed_at: string | null;
    closed_by: Worker | null;
    replies: WorkReply[];
}

export interface WorkNotes {
    version: number;
    next_id: number;
    items: WorkItem[];
}

/** An item as it is asked for, before it has an id or a timestamp. */
export interface NewWorkItem {
    kind: WorkItemKind;
    target: WorkTarget;
    title: string;
    body?: string | null;
    excerpt?: string | null;
    audience?: Audience;
}

/**
 * The fields of an item that may be changed afterwards.
 *
 * An absent field is left alone; an empty string in `body` or `excerpt` clears
 * it.
 */
export interface WorkItemPatch {
    title?: string;
    body?: string;
    excerpt?: string;
    target?: WorkTarget;
    audience?: Audience;
    status?: WorkStatus;
}
