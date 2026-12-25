import { describe, expect, it } from 'vitest';
import {
    EMPTY_SELECTION,
    applyGesture,
    gestureOf,
    pruneSelection,
    selectedInOrder,
    type RowSelection,
} from './rowSelection';

const ROWS = ['a', 'b', 'c', 'd', 'e', 'f'];

/** Apply a run of gestures in order, from nothing. */
function pick(...moves: [string, Parameters<typeof applyGesture>[3]][]): RowSelection {
    return moves.reduce(
        (state, [row, gesture]) => applyGesture(state, ROWS, row, gesture),
        EMPTY_SELECTION,
    );
}

const picked = (state: RowSelection) => selectedInOrder(state, ROWS);

describe('gestureOf', () => {
    it('reads the modifiers, shift winning over cmd', () => {
        const flags = (shiftKey: boolean, metaKey = false, ctrlKey = false) =>
            ({ shiftKey, metaKey, ctrlKey });
        expect(gestureOf(flags(false))).toBe('replace');
        expect(gestureOf(flags(false, true))).toBe('toggle');
        expect(gestureOf(flags(false, false, true))).toBe('toggle');
        expect(gestureOf(flags(true))).toBe('extend');
        expect(gestureOf(flags(true, true))).toBe('extend');
    });
});

describe('applyGesture', () => {
    it('takes one row on a plain click, and resets the base', () => {
        const state = pick(['c', 'toggle'], ['e', 'replace']);
        expect(picked(state)).toEqual(['e']);
        expect(state.anchor).toBe('e');
        expect([...state.base]).toEqual([]);
    });

    it('keeps a plain click on the only picked row picked, by default', () => {
        expect(picked(pick(['c', 'replace'], ['c', 'replace']))).toEqual(['c']);
    });

    it('clears it instead where a screen asks for that', () => {
        const once = applyGesture(EMPTY_SELECTION, ROWS, 'c', 'replace');
        const twice = applyGesture(once, ROWS, 'c', 'replace', { clearWhenOnly: true });
        expect(picked(twice)).toEqual([]);
    });

    it('adds and drops one row on cmd-click', () => {
        const state = pick(['b', 'replace'], ['d', 'toggle'], ['f', 'toggle']);
        expect(picked(state)).toEqual(['b', 'd', 'f']);
        expect(picked(applyGesture(state, ROWS, 'd', 'toggle'))).toEqual(['b', 'f']);
    });

    it('takes the run from the anchor on shift-click, either way round', () => {
        expect(picked(pick(['b', 'replace'], ['e', 'extend']))).toEqual(['b', 'c', 'd', 'e']);
        expect(picked(pick(['e', 'replace'], ['b', 'extend']))).toEqual(['b', 'c', 'd', 'e']);
    });

    it('keeps the scatter when a shift follows a cmd-click', () => {
        // The Finder rule: the run joins what was already picked.
        const state = pick(['a', 'replace'], ['c', 'toggle'], ['e', 'extend']);
        expect(picked(state)).toEqual(['a', 'c', 'd', 'e']);
    });

    it('re-derives a second shift instead of piling run on run', () => {
        // Shift out to e, then back to c: the first run must not survive.
        const state = pick(['a', 'replace'], ['e', 'extend'], ['c', 'extend']);
        expect(picked(state)).toEqual(['a', 'b', 'c']);
    });

    it('leaves the anchor where it was while shifting', () => {
        const state = pick(['b', 'replace'], ['e', 'extend'], ['d', 'extend']);
        expect(state.anchor).toBe('b');
    });

    it('picks one row when a shift has no anchor to measure from', () => {
        expect(picked(applyGesture(EMPTY_SELECTION, ROWS, 'd', 'extend'))).toEqual(['d']);
    });

    it('picks one row when the anchor is no longer displayed', () => {
        // 'b' folded away between the two clicks: there is no run to take.
        const state = pick(['b', 'replace']);
        const after = applyGesture(state, ['a', 'e', 'f'], 'f', 'extend');
        expect(picked(after)).toEqual(['f']);
    });

    it('measures the run over the displayed rows only', () => {
        // What a fold does: b, c and d are hidden, so a shift across them takes
        // the two rows that are showing and nothing underneath.
        const shown = ['a', 'e'];
        const state = applyGesture(EMPTY_SELECTION, shown, 'a', 'replace');
        expect(selectedInOrder(applyGesture(state, shown, 'e', 'extend'), ROWS))
            .toEqual(['a', 'e']);
    });
});

describe('pruneSelection', () => {
    it('drops what is gone, from the selection and the base alike', () => {
        const state = pick(['a', 'replace'], ['c', 'toggle'], ['e', 'toggle']);
        const pruned = pruneSelection(state, new Set(['a', 'e']));
        expect(picked(pruned)).toEqual(['a', 'e']);
        expect([...pruned.base].sort()).toEqual(['a', 'e']);
    });

    it('clears an anchor that went with it', () => {
        const state = pick(['c', 'replace']);
        expect(pruneSelection(state, new Set(['a', 'b'])).anchor).toBeNull();
    });

    it('returns the same state when nothing had to go', () => {
        const state = pick(['a', 'replace'], ['c', 'toggle']);
        expect(pruneSelection(state, new Set(ROWS))).toBe(state);
    });
});
