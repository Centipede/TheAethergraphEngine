/**
 * Folding a flat row list back into a tree: which rows a set of folded parents
 * hides, and the two walks the keyboard needs.
 *
 * `GET /structure/view` answers with the tree flattened in pre-order -- a parent
 * always precedes its subsections -- and every row carries its `depth` and its
 * `parent_path_full`. That is enough to fold without rebuilding the tree, which
 * is the point: the Codex reads the server's composed paths and never derives a
 * second copy of the structure.
 */
import type { SectionRow } from '../types';

/** Whether a row has subsections, and so something to fold. */
export function hasSubsections(row: SectionRow): boolean {
    return row.section.subsections.length > 0;
}

/**
 * The rows left showing once `collapsed` is folded away.
 *
 * A row is hidden when any ancestor is folded, which falls out of one pass:
 * a parent is seen before its children, so a child need only ask whether its
 * own parent was folded or was itself hidden.
 */
export function visibleRows(
    rows: SectionRow[],
    collapsed: ReadonlySet<string>,
): SectionRow[] {
    if (!collapsed.size) return rows;

    const hidden = new Set<string>();
    const out: SectionRow[] = [];
    for (const row of rows) {
        const parent = row.parent_path_full;
        if (parent !== null && (collapsed.has(parent) || hidden.has(parent))) {
            hidden.add(row.path_full);
            continue;
        }
        out.push(row);
    }
    return out;
}

/**
 * Whether `path` sits anywhere under `ancestor`.
 *
 * Walked through `parent_path_full` rather than by comparing the paths as
 * strings: `path_full` is composed by the server and a prefix test would be
 * guessing at its separator.
 */
export function isDescendantOf(
    rows: SectionRow[],
    path: string,
    ancestor: string,
): boolean {
    const parents = new Map(rows.map((row) => [row.path_full, row.parent_path_full]));
    let at = parents.get(path) ?? null;
    const seen = new Set<string>();
    while (at !== null && !seen.has(at)) {
        if (at === ancestor) return true;
        seen.add(at);
        at = parents.get(at) ?? null;
    }
    return false;
}

/** The first subsection of `path`, or null -- what Right arrow steps into. */
export function firstChildOf(rows: SectionRow[], path: string): SectionRow | null {
    return rows.find((row) => row.parent_path_full === path) ?? null;
}
