import { describe, expect, it } from 'vitest';
import type { Page } from '../types';
import {
    buildPageOrder,
    describeSelection,
    describeSpan,
    formatPageRanges,
    parsePageRanges,
} from './pageRanges';

/** A page database is only consulted for `index` and `name` here. */
function book(...names: string[]): Page[] {
    return names.map((name, index) => ({ index, name }) as Page);
}

/** Roman front matter, then body, the shape of a real scanned book. */
const mixed = book('i', 'ii', 'iii', 'iv', 'v', 'vi', 'vii', 'viii', 'ix', 'x',
    '1', '2', '3', '4', '5', '6', '7', '8', '9', '10');

/** An appendix, where the printed names carry dashes of their own. */
const dashed = book('A-1', 'A-2', 'A-3', 'B-1', 'B-2', 'B-3', 'B-4', 'B-5');

function names(spec: string, pages: Page[]): string[] {
    const order = buildPageOrder(pages);
    const { indices, errors } = parsePageRanges(spec, order);
    expect(errors).toEqual([]);
    return indices.map((i) => order.nameAt(i)!);
}

describe('parsePageRanges', () => {
    it('reads a single page', () => {
        expect(names('3', mixed)).toEqual(['3']);
    });

    it('reads a range of plain numbers', () => {
        expect(names('1-4', mixed)).toEqual(['1', '2', '3', '4']);
    });

    it('reads a range of roman numerals, which do not sort as text', () => {
        expect(names('vii-x', mixed)).toEqual(['vii', 'viii', 'ix', 'x']);
    });

    it('spans two naming schemes, because the span is over book order', () => {
        expect(names('ix-2', mixed)).toEqual(['ix', 'x', '1', '2']);
    });

    it('reads a comma-separated list of singles and ranges', () => {
        expect(names('i, 1-3, 10', mixed)).toEqual(['i', '1', '2', '3', '10']);
    });

    it('merges overlapping ranges without duplicating pages', () => {
        expect(names('1-4, 3-6', mixed)).toEqual(['1', '2', '3', '4', '5', '6']);
    });

    it('takes a dashed page name as one page, not a broken range', () => {
        expect(names('A-2', dashed)).toEqual(['A-2']);
    });

    it('ranges between dashed names when the operator is spaced', () => {
        expect(names('A-2 - B-2', dashed)).toEqual(['A-2', 'A-3', 'B-1', 'B-2']);
    });

    it('ranges between dashed names even unspaced', () => {
        expect(names('A-2-B-2', dashed)).toEqual(['A-2', 'A-3', 'B-1', 'B-2']);
    });

    it('accepts an en dash, which is what a copied group label contains', () => {
        expect(names('A-1 – A-3', dashed)).toEqual(['A-1', 'A-2', 'A-3']);
    });

    it('accepts a range written backwards', () => {
        expect(names('4-1', mixed)).toEqual(['1', '2', '3', '4']);
    });

    it('tolerates whitespace slop', () => {
        expect(names('  1 -  3 ,,  5  ', mixed)).toEqual(['1', '2', '3', '5']);
    });

    it('matches a name case-insensitively', () => {
        expect(names('VII', mixed)).toEqual(['vii']);
        expect(names('a-2', dashed)).toEqual(['A-2']);
    });

    it('refuses to guess when two pages differ only by case', () => {
        const order = buildPageOrder(book('a', 'A'));
        expect(order.indexOf('a')).toBe(0);
        expect(order.indexOf('A')).toBe(1);
        expect(parsePageRanges('A', order).indices).toEqual([1]);
        // A third spelling is ambiguous between them, so it resolves to neither.
        expect(parsePageRanges('Á', order).errors).toHaveLength(1);
    });

    it('treats an empty spec as nothing asked for, not nothing found', () => {
        const order = buildPageOrder(mixed);
        expect(parsePageRanges('', order)).toEqual({ indices: [], errors: [] });
        expect(parsePageRanges('   ', order)).toEqual({ indices: [], errors: [] });
    });

    it('reports an unknown token by name and still parses the rest', () => {
        const order = buildPageOrder(mixed);
        const { indices, errors } = parsePageRanges('1-2, zzz, 5', order);
        expect(indices.map((i) => order.nameAt(i))).toEqual(['1', '2', '5']);
        expect(errors).toEqual(['No page named "zzz"']);
    });

    it('reports a range whose far end names nothing', () => {
        const order = buildPageOrder(mixed);
        expect(parsePageRanges('1-99', order).errors).toEqual(['No page named "1-99"']);
    });
});

describe('formatPageRanges', () => {
    it('condenses runs and leaves singles alone', () => {
        const order = buildPageOrder(mixed);
        // Book positions of 1-6 are 10..15; 10 is position 19.
        expect(formatPageRanges([10, 11, 12, 13, 14, 15, 19], order)).toBe('1-6, 10');
    });

    it('condenses the example from the brief', () => {
        const order = buildPageOrder(book(...Array.from({ length: 220 }, (_, i) => String(i + 1))));
        const indices = [3, 4, 5, 6, 7, 8, 87, 199];
        expect(formatPageRanges(indices, order)).toBe('4-9, 88, 200');
    });

    it('writes a two-page run as a range', () => {
        const order = buildPageOrder(mixed);
        expect(formatPageRanges([0, 1], order)).toBe('i-ii');
    });

    it('sorts and de-duplicates what it is given', () => {
        const order = buildPageOrder(mixed);
        expect(formatPageRanges([2, 0, 1, 2], order)).toBe('i-iii');
    });

    it('spaces the dash when an endpoint name carries one', () => {
        const order = buildPageOrder(dashed);
        expect(formatPageRanges([1, 2, 3, 4], order)).toBe('A-2 - B-2');
        expect(formatPageRanges([1], order)).toBe('A-2');
    });

    it('skips positions no page occupies, since they cannot be named', () => {
        const order = buildPageOrder(mixed);
        expect(formatPageRanges([0, 999], order)).toBe('i');
    });

    it('writes nothing for nothing', () => {
        expect(formatPageRanges([], buildPageOrder(mixed))).toBe('');
    });
});

describe('the round trip', () => {
    for (const [label, pages, indices] of [
        ['mixed naming', mixed, [0, 1, 2, 6, 10, 11, 12, 19]],
        ['dashed names', dashed, [0, 1, 2, 4, 5, 6, 7]],
        ['dashed singles', dashed, [1, 3, 5]],
        ['one page', mixed, [7]],
        ['every page', dashed, [0, 1, 2, 3, 4, 5, 6, 7]],
    ] as [string, Page[], number[]][]) {
        it(`survives ${label}`, () => {
            const order = buildPageOrder(pages);
            const spec = formatPageRanges(indices, order);
            const back = parsePageRanges(spec, order);
            expect(back.errors).toEqual([]);
            expect(back.indices).toEqual(indices);
        });
    }
});

describe('describeSelection', () => {
    const named = book('1', '2', '3', '4', '5');

    function pick(pages: Page[], ...indices: number[]): Page[] {
        return pages.filter((page) => indices.includes(page.index));
    }

    it('says how many and which', () => {
        expect(describeSelection(named, pick(named, 0, 1, 2))).toBe('3 pages: 1-3');
    });

    it('counts one page in the singular', () => {
        expect(describeSelection(named, pick(named, 0))).toBe('1 page: 1');
    });

    it('condenses the way the range field parses', () => {
        expect(describeSelection(named, pick(named, 0, 1, 4))).toBe('3 pages: 1-2, 5');
    });

    it('reports nothing selected', () => {
        expect(describeSelection(named, [])).toBe('No pages selected');
    });

    it('warns that unnamed pages will be skipped', () => {
        // An unnamed page has no position in the page order, so it cannot be
        // written into a spec -- and the server skips it for the same reason.
        const mixed = [
            { index: 0, name: '1' } as Page,
            { index: 1, name: '' } as Page,
        ];
        expect(describeSelection(mixed, mixed)).toBe(
            '2 pages: 1 — 1 unnamed, will be skipped',
        );
    });

    it('does not pretend to name a selection of entirely unnamed pages', () => {
        const none = [
            { index: 0, name: '' } as Page,
            { index: 1, name: '' } as Page,
        ];
        expect(describeSelection(none, none)).toBe(
            '2 pages — 2 unnamed, will be skipped',
        );
    });
});

describe('describeSpan', () => {
    it('collapses a one-page span to the page', () => {
        expect(describeSpan('vii', 'vii')).toBe('vii');
    });

    it('writes a span with an en dash, to read rather than to re-parse', () => {
        expect(describeSpan('vii', 'xvi')).toBe('vii – xvi');
    });
});
