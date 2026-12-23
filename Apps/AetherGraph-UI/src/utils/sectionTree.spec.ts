import { describe, expect, it } from 'vitest';
import type { Section, SectionRow } from '../types';
import {
    firstChildOf,
    foldablePaths,
    hasSubsections,
    isDescendantOf,
    visibleRows,
} from './sectionTree';

/**
 * A book of three chapters, the first with two sections and a subsection under
 * the second of them -- flattened the way `GET /structure/view` flattens it.
 *
 *   I            chapter
 *   I.1            section
 *   I.2            section
 *   I.2.a            subsection
 *   II           chapter
 *   III          chapter
 */
function row(path: string, parent: string | null, depth: number, children = 0): SectionRow {
    const section = {
        path_id: path.split('.').pop() ?? path,
        kind: 'chapter',
        title: path,
        number_code: path,
        pure_title: null,
        title_prefix: null,
        subsection_default_flow: null,
        is_linked: false,
        is_orphaned: false,
        is_suggested: false,
        headline: null,
        subsection_type: 'sections',
        // Only the count is read, so stand-ins are enough.
        subsections: Array.from({ length: children }, () => ({} as Section)),
    } as Section;
    return {
        section,
        path_full: path,
        path_coded: path,
        depth,
        is_flow: false,
        is_default_flow: false,
        parent_path_full: parent,
    };
}

const BOOK: SectionRow[] = [
    row('I', null, 0, 2),
    row('I.1', 'I', 1),
    row('I.2', 'I', 1, 1),
    row('I.2.a', 'I.2', 2),
    row('II', null, 0),
    row('III', null, 0),
];

const paths = (rows: SectionRow[]) => rows.map((r) => r.path_full);

describe('hasSubsections', () => {
    it('is true only where there is something to fold', () => {
        expect(hasSubsections(BOOK[0])).toBe(true);
        expect(hasSubsections(BOOK[1])).toBe(false);
    });
});

describe('visibleRows', () => {
    it('returns the rows themselves when nothing is folded', () => {
        expect(visibleRows(BOOK, new Set())).toBe(BOOK);
    });

    it('hides a folded parent\'s subsections but keeps the parent', () => {
        expect(paths(visibleRows(BOOK, new Set(['I.2'])))).toEqual([
            'I', 'I.1', 'I.2', 'II', 'III',
        ]);
    });

    it('hides a whole subtree, not just the children one level down', () => {
        // I.2.a is hidden by I even though I.2 itself is not folded: the fold
        // is inherited, which is the case a one-level filter gets wrong.
        expect(paths(visibleRows(BOOK, new Set(['I'])))).toEqual(['I', 'II', 'III']);
    });

    it('ignores a folded path the book no longer holds', () => {
        expect(paths(visibleRows(BOOK, new Set(['IX'])))).toEqual(paths(BOOK));
    });
});

describe('isDescendantOf', () => {
    it('follows the parent chain all the way up', () => {
        expect(isDescendantOf(BOOK, 'I.2.a', 'I')).toBe(true);
        expect(isDescendantOf(BOOK, 'I.2.a', 'I.2')).toBe(true);
    });

    it('is false for a row\'s own path, a sibling and an unrelated branch', () => {
        expect(isDescendantOf(BOOK, 'I', 'I')).toBe(false);
        expect(isDescendantOf(BOOK, 'I.1', 'I.2')).toBe(false);
        expect(isDescendantOf(BOOK, 'II', 'I')).toBe(false);
    });
});

describe('firstChildOf', () => {
    it('finds the first subsection in book order', () => {
        expect(firstChildOf(BOOK, 'I')?.path_full).toBe('I.1');
    });

    it('is null for a leaf', () => {
        expect(firstChildOf(BOOK, 'II')).toBeNull();
    });
});

describe('foldablePaths', () => {
    it('keeps only the rows the press changes, in book order', () => {
        expect(foldablePaths(BOOK, ['I.2', 'I', 'II'], new Set(), true))
            .toEqual(['I', 'I.2']);
    });

    it('drops the rows already in the state asked for', () => {
        expect(foldablePaths(BOOK, ['I', 'I.2'], new Set(['I']), true))
            .toEqual(['I.2']);
        expect(foldablePaths(BOOK, ['I', 'I.2'], new Set(['I']), false))
            .toEqual(['I']);
    });

    it('is empty when there is nothing to fold', () => {
        expect(foldablePaths(BOOK, ['I.1', 'II', 'III'], new Set(), true)).toEqual([]);
        expect(foldablePaths(BOOK, [], new Set(['I']), false)).toEqual([]);
    });

    it('ignores paths the view no longer holds', () => {
        expect(foldablePaths(BOOK, ['IV'], new Set(), true)).toEqual([]);
    });
});
