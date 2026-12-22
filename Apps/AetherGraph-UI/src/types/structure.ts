export interface SectionHeadline {
    page: string;
    block_id: string;
}

export type SubsectionType = 'sections' | 'flows';

export type SectionKind =
    | 'part'
    | 'chapter'
    | 'section'
    | 'subsection'
    | 'subsubsection'
    | 'subsubsubsection'
    | 'subsubsubsubsection';

/**
 * A node of the structure tree: a numbered section, or a flow.
 *
 * Which of the two is not stored. The parent's `subsection_type` already says
 * whether its children are sections or flows, and no parent may mix them, so a
 * node's own kind follows from where it sits — see `SectionRow.is_flow`, which
 * the server derives.
 */
export interface Section {
    path_id: string;
    kind: SectionKind;
    title: string;
    /**
     * The bare code this node contributes to a coded path: `IV`, not
     * `Chapter IV` — codes are joined with dots.
     *
     * Required of every node but one, and unique among its siblings. The
     * exception is a parent's default flow, which carries none: that is what
     * makes the default flow transparent. Null is therefore either a default flow
     * or a fault to report, never a cue to fall back on `path_id`.
     */
    number_code: string | null;
    /** The name alone, stripped of its designation: `The Mongol Invasion`. */
    pure_title: string | null;
    /**
     * The printed designation: `Chapter IV`. Normally composed from the level's
     * word and the code, and stored only where the book breaks its own pattern.
     */
    title_prefix: string | null;
    /**
     * The `path_id` of the default child flow, when `subsection_type` is
     * `flows`: the track a bare coded path resolves to.
     *
     * Obligatory whenever the children are flows. It sits on the parent rather
     * than as a flag on each flow because the invariant is about the sibling
     * set — exactly one default — which a per-node boolean cannot enforce.
     */
    subsection_default_flow: string | null;
    is_linked: boolean;
    is_orphaned: boolean;
    is_suggested: boolean;
    headline: SectionHeadline | null;
    subsection_type: SubsectionType;
    subsections: Section[];
}

export interface Headline {
    page: string;
    block_id: string;
    is_linked: boolean;
    /**
     * The heading level, copied from the hOCR block the row points at.
     *
     * Null for rows written before the field existed; Assist mode's
     * "Inject headlines" fills them in. Treat null as "not known", never as a
     * level -- see `admitsKind` in `utils/sectionKinds.ts`.
     */
    kind: SectionKind | null;
}

export interface StructureDb {
    sections: Section[];
    headlines: Headline[];
}

/**
 * One section, as `GET /structure/view` reports it: the stored section plus the
 * two addresses that are composed by walking the tree.
 *
 * `path_full` and `path_coded` are derived, not stored, and the server composes
 * them so that the Codex, validation and the MCP tools all read the same
 * answer. They change when a section is reparented or renumbered, never by
 * being typed into, so the editor shows them read-only and the view is
 * refetched after each save.
 */
export interface SectionRow {
    section: Section;
    path_full: string;
    path_coded: string;
    depth: number;
    /** Whether this is a parallel track. Derived from the parent, never stored. */
    is_flow: boolean;
    /** Whether this is the parent's transparent default flow. */
    is_default_flow: boolean;
    parent_path_full: string | null;
}

export type ProblemKind =
    | 'missing_code'
    | 'duplicate_sibling_code'
    | 'no_default_flow'
    | 'unknown_default_flow'
    | 'default_flow_has_code'
    | 'stale_default_flow'
    | 'duplicate_coded_path'
    | 'duplicate_sibling_path_id';

export interface StructureProblem {
    path_full: string;
    kind: ProblemKind;
    message: string;
}

/**
 * The whole tree as the Codex reads it.
 *
 * `flow_names` and `default_flow_name` come from the project overview: the
 * *Add flows* tool offers that list and nothing else, so that a flow means the
 * same thing in every chapter of the book. A null `default_flow_name` means the
 * book marks no default flow, which the tool has to report rather than work
 * around.
 */
export interface StructureView {
    rows: SectionRow[];
    /**
     * The tree itself, for the headlines: a headline is not a section, so it
     * appears in no row, and the outline in the sidebar is built from this.
     */
    structure: StructureDb;
    problems: StructureProblem[];
    flow_names: string[];
    default_flow_name: string | null;
    /**
     * What the operation just performed changed, and what it left alone. Only
     * on the answer to an edit; absent from a plain read.
     *
     * `skipped` is not an error list. It is the record of work already done by
     * hand that the operation deliberately did not overwrite, and it is worth
     * showing: a sweep that reports nothing changed because everything was
     * already set reads very differently from one that failed.
     */
    changed?: string[];
    skipped?: string[];
}

/**
 * A headline picked out in the outline, on its way to becoming a section.
 *
 * `page` and `block_id` are the identity — the same pair `Headline` carries —
 * and `kind` rides along so the tool can say what levels are in the selection
 * before the server is asked to do anything with it.
 */
export interface HeadlineSelection {
    page: string;
    block_id: string;
    kind: SectionKind | null;
}
