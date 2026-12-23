/**
 * Picking rows the way Finder and Explorer pick files: a plain click takes
 * one, cmd/ctrl adds or drops one, shift takes the run from the anchor, and a
 * selection may have holes in it.
 *
 * Kept here, away from any component, because the interesting part is pure --
 * a list of ids in display order, a gesture, and what the selection becomes --
 * and because two screens are meant to share it. The ids are opaque: the Codex
 * passes `path_full`, the outline would pass `page/block_id`.
 */

export interface RowSelection {
    /** Everything picked. Unordered: read it back against the display list. */
    selected: ReadonlySet<string>;
    /** Where a shift measures from. */
    anchor: string | null;
    /**
     * The selection as it stood when the anchor was last set.
     *
     * The piece that makes a shift after a cmd-click behave: a shift is always
     * `base` plus the run, so dragging the end of a run back shrinks it instead
     * of leaving the longer one behind, while whatever was picked before the
     * anchor survives every shift.
     */
    base: ReadonlySet<string>;
}

export const EMPTY_SELECTION: RowSelection = {
    selected: new Set(),
    anchor: null,
    base: new Set(),
};

/**
 * What a click means.
 *
 * `extend` is shift, `toggle` is cmd or ctrl, `replace` is a plain click. Shift
 * wins when both are held, which is what both desktops do.
 */
export type SelectionGesture = 'replace' | 'toggle' | 'extend';

export function gestureOf(
    event: { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean },
): SelectionGesture {
    if (event.shiftKey) return 'extend';
    if (event.metaKey || event.ctrlKey) return 'toggle';
    return 'replace';
}

export interface GestureOptions {
    /**
     * Whether a plain click on the one row already picked clears the selection
     * instead of re-picking it -- a way back to nothing without a button.
     *
     * The outline wants this; the table does not, because its cursor and its
     * properties pane follow the click and an empty table selection would read
     * as a bug rather than as a choice.
     */
    clearWhenOnly?: boolean;
}

function runBetween(rows: string[], from: string, to: string): string[] | null {
    const a = rows.indexOf(from);
    const b = rows.indexOf(to);
    if (a < 0 || b < 0) return null;
    return rows.slice(Math.min(a, b), Math.max(a, b) + 1);
}

/**
 * The selection after one gesture on `row`.
 *
 * `rows` is the list as it is displayed -- what a fold or a filter leaves
 * showing, in order -- because that is what a run is measured over: shift-click
 * across ten folded chapters takes those ten and nothing hidden under them.
 *
 * Returns a new state; nothing here mutates.
 */
export function applyGesture(
    state: RowSelection,
    rows: string[],
    row: string,
    gesture: SelectionGesture,
    options: GestureOptions = {},
): RowSelection {
    if (gesture === 'extend' && state.anchor !== null) {
        const run = runBetween(rows, state.anchor, row);
        // An anchor that is no longer displayed -- folded away, filtered out --
        // can measure nothing, so the shift falls back to picking one row.
        if (run) {
            return {
                selected: new Set([...state.base, ...run]),
                anchor: state.anchor,
                base: state.base,
            };
        }
    }

    if (gesture === 'toggle') {
        const next = new Set(state.selected);
        if (next.has(row)) next.delete(row);
        else next.add(row);
        // The anchor moves to where the pointer last was, and the base becomes
        // everything picked: a shift from here keeps the scatter and adds a run.
        return { selected: next, anchor: row, base: new Set(next) };
    }

    const only = state.selected.size === 1 && state.selected.has(row);
    if (options.clearWhenOnly && only) {
        return { selected: new Set(), anchor: row, base: new Set() };
    }
    return { selected: new Set([row]), anchor: row, base: new Set() };
}

/**
 * Drop every id that is not in `live`.
 *
 * Two jobs, one rule. An edit that reshapes the tree rewrites addresses, so a
 * selection held across it can name sections that no longer exist; and a fold
 * takes rows off the screen, which must take them out of the selection too --
 * the tools act on what is picked, and nobody can unpick what they cannot see.
 *
 * Returns the state itself when nothing had to go, so a watcher can compare by
 * identity and not churn.
 */
export function pruneSelection(state: RowSelection, live: ReadonlySet<string>): RowSelection {
    const keep = (id: string) => live.has(id);
    const selected = [...state.selected].filter(keep);
    const base = [...state.base].filter(keep);
    const anchorLost = state.anchor !== null && !live.has(state.anchor);

    if (selected.length === state.selected.size
        && base.length === state.base.size
        && !anchorLost) {
        return state;
    }
    return {
        selected: new Set(selected),
        base: new Set(base),
        anchor: anchorLost ? null : state.anchor,
    };
}

/** The picked ids in display order, which is the order an operation is sent in. */
export function selectedInOrder(state: RowSelection, rows: string[]): string[] {
    return rows.filter(id => state.selected.has(id));
}
