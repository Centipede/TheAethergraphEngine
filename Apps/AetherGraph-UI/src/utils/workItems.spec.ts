import { describe, expect, it } from 'vitest';
import type { Page } from '../types';
import type { WorkItem, WorkItemKind, WorkScope } from '../types/worknotes';
import {
    WORK_ITEM_KINDS,
    applyFilter,
    emptyFilter,
    entryAfter,
    filterByPageSpec,
    folioRouteFor,
    formatWhen,
    kindMeta,
    kindsForScope,
    matchesFilter,
    openCount,
    openCountFor,
    pageQueue,
    queuePages,
    sortForDisplay,
    stemOfScan,
    stepToPageWithWork,
} from './workItems';

/** A book whose scans are named after their printed pages, the simple case. */
function book(...names: string[]): Page[] {
    return names.map((name, index) => ({ index, name, scan: `side-${name}.jpg` }) as Page);
}

/** Roman front matter, then body: the shape of a real scanned book. */
const mixed = book('i', 'ii', 'iii', 'iv', 'v', '1', '2', '3', '4', '5');

/** An appendix, where printed names carry dashes of their own. */
const dashed = book('A-1', 'A-2', 'A-3', 'B-1', 'B-2');

let counter = 0;

function item(partial: Partial<WorkItem> & { kind?: WorkItemKind } = {}): WorkItem {
    counter += 1;
    const scope: WorkScope = partial.target?.scope ?? 'book';
    return {
        id: `wi-${counter}`,
        kind: partial.kind ?? 'note',
        status: 'open',
        target: { scope, page: null, section: null, element_ids: [] },
        title: 'A title',
        body: null,
        excerpt: null,
        author: { by: 'human', label: null },
        audience: 'anyone',
        created_at: '2026-12-12T09:00:00Z',
        updated_at: '2026-12-12T09:00:00Z',
        closed_at: null,
        closed_by: null,
        replies: [],
        ...partial,
    };
}

function onPage(name: string, partial: Partial<WorkItem> = {}): WorkItem {
    return item({
        ...partial,
        kind: partial.kind ?? 'rescan',
        target: {
            scope: 'page',
            page: `side-${name}`,
            section: null,
            element_ids: [],
            ...(partial.target ?? {}),
        },
    });
}

describe('the vocabulary', () => {
    it('stays small, because the server holds the same five', () => {
        expect(WORK_ITEM_KINDS.map((meta) => meta.kind)).toEqual([
            'note',
            'message',
            'rescan',
            'fix_hocr',
            'interpret_word',
        ]);
    });

    it('lets only notes and messages be filed off a page', () => {
        // Mirrors WorkItemKind::allows_scope on the server. A book-level
        // "rescan this page" would not say which page.
        expect(kindsForScope('book').map((m) => m.kind)).toEqual(['note', 'message']);
        expect(kindsForScope('section').map((m) => m.kind)).toEqual(['note', 'message']);
        expect(kindsForScope('page').map((m) => m.kind)).toHaveLength(5);
    });

    it('marks the two kinds that are meaningless without element ids', () => {
        const required = WORK_ITEM_KINDS.filter((m) => m.requiresIds).map((m) => m.kind);
        expect(required).toEqual(['fix_hocr', 'interpret_word']);
        // A rescan naming no ids means the whole page, which is the commonest
        // rescan request there is.
        expect(kindMeta('rescan').requiresIds).toBe(false);
    });

    it('shows a kind this build has never heard of rather than dropping it', () => {
        const meta = kindMeta('invented_later' as WorkItemKind);
        expect(meta.label).toBe('invented_later');
        expect(meta.scopes).toContain('page');
    });

    it('sends a rescan to Recognise and everything else to Edit', () => {
        expect(folioRouteFor('rescan')).toBe('folios-recognise');
        expect(folioRouteFor('fix_hocr')).toBe('folios-edit');
        expect(folioRouteFor('interpret_word')).toBe('folios-edit');
    });
});

describe('stemOfScan', () => {
    it('drops the extension and nothing else', () => {
        expect(stemOfScan('side-011.jpg')).toBe('side-011');
        expect(stemOfScan('prolog-5.png')).toBe('prolog-5');
        expect(stemOfScan('A-2.tiff')).toBe('A-2');
        expect(stemOfScan('no-extension')).toBe('no-extension');
    });
});

describe('matchesFilter', () => {
    it('shows open items by default and done ones only when asked', () => {
        const open = item();
        const done = item({ status: 'done' });

        expect(matchesFilter(open, emptyFilter())).toBe(true);
        expect(matchesFilter(done, emptyFilter())).toBe(false);
        expect(matchesFilter(done, { ...emptyFilter(), status: 'done' })).toBe(true);
        expect(matchesFilter(open, { ...emptyFilter(), status: 'all' })).toBe(true);
        expect(matchesFilter(done, { ...emptyFilter(), status: 'all' })).toBe(true);
    });

    it('treats an empty kind or scope list as "every one of them"', () => {
        const note = item();
        expect(matchesFilter(note, { ...emptyFilter(), kinds: [], scopes: [] })).toBe(true);
        expect(matchesFilter(note, { ...emptyFilter(), kinds: ['message'] })).toBe(false);
        expect(matchesFilter(note, { ...emptyFilter(), kinds: ['note', 'message'] })).toBe(true);
        expect(matchesFilter(note, { ...emptyFilter(), scopes: ['page'] })).toBe(false);
    });

    it('filters by who the item is waiting on', () => {
        const forAgent = item({ audience: 'agent' });
        expect(matchesFilter(forAgent, { ...emptyFilter(), audience: 'agent' })).toBe(true);
        expect(matchesFilter(forAgent, { ...emptyFilter(), audience: 'human' })).toBe(false);
        expect(matchesFilter(forAgent, { ...emptyFilter(), audience: 'all' })).toBe(true);
    });

    it('filters by who wrote it, separately from who it waits on', () => {
        // "What did the AI leave me" and "what did I ask the AI for" are
        // different questions, and the second one is an item I wrote.
        const mine = item({ author: { by: 'human', label: null }, audience: 'agent' });
        const theirs = item({ author: { by: 'agent', label: 'Claude' }, audience: 'human' });

        expect(matchesFilter(mine, { ...emptyFilter(), author: 'human' })).toBe(true);
        expect(matchesFilter(mine, { ...emptyFilter(), author: 'agent' })).toBe(false);
        expect(matchesFilter(theirs, { ...emptyFilter(), author: 'agent' })).toBe(true);
        expect(matchesFilter(theirs, { ...emptyFilter(), author: 'all' })).toBe(true);

        const asked = { ...emptyFilter(), author: 'human' as const, audience: 'agent' as const };
        expect(matchesFilter(mine, asked)).toBe(true);
        expect(matchesFilter(theirs, asked)).toBe(false);
    });

    it('searches the body, the excerpt, the ids, the replies and the id', () => {
        const found = item({
            title: 'Paragraph runs on',
            body: 'The boundary sits a line too low',
            excerpt: 'hvilket ikke kan bestrides',
            target: { scope: 'page', page: 'side-011', section: null, element_ids: ['par_1_4'] },
            replies: [{ by: 'human', label: null, at: '2026-12-12T10:00:00Z', text: 'Split done' }],
        });

        for (const needle of ['boundary', 'bestrides', 'par_1_4', 'split', found.id]) {
            expect(matchesFilter(found, { ...emptyFilter(), text: needle })).toBe(true);
        }
        expect(matchesFilter(found, { ...emptyFilter(), text: 'footnote' })).toBe(false);
    });

    it('ignores case and surrounding space in the search', () => {
        const found = item({ title: 'Frontispiece' });
        expect(matchesFilter(found, { ...emptyFilter(), text: '  FRONTIS  ' })).toBe(true);
    });
});

describe('filterByPageSpec', () => {
    it('speaks printed page names, including Roman front matter', () => {
        const items = [onPage('ii'), onPage('iv'), onPage('2')];

        const kept = filterByPageSpec(items, 'i-iii', mixed);

        expect(kept.map((i) => i.target.page)).toEqual(['side-ii']);
    });

    it('handles printed names that contain dashes of their own', () => {
        const items = [onPage('A-2'), onPage('B-1'), onPage('B-2')];

        // A bare `A-2` is one page, and a spaced dash is the range operator --
        // the rules live in pageRanges.ts, and this is them reaching work items.
        expect(filterByPageSpec(items, 'A-2', dashed).map((i) => i.target.page))
            .toEqual(['side-A-2']);
        expect(filterByPageSpec(items, 'A-2 - B-1', dashed).map((i) => i.target.page))
            .toEqual(['side-A-2', 'side-B-1']);
    });

    it('keeps everything when no spec is given', () => {
        const items = [item(), onPage('ii')];
        expect(filterByPageSpec(items, '   ', mixed)).toHaveLength(2);
    });

    it('drops book-level items once a page range is asked for', () => {
        // A page filter is a question about pages; a book note is not an answer.
        const items = [item(), onPage('ii')];
        expect(filterByPageSpec(items, 'i-v', mixed).map((i) => i.target.scope)).toEqual(['page']);
    });

    it('drops an item whose page the book no longer holds', () => {
        const items = [onPage('ii'), onPage('deleted')];
        expect(filterByPageSpec(items, 'i-v', mixed).map((i) => i.target.page))
            .toEqual(['side-ii']);
    });

    it('ignores a spec naming no page rather than keeping everything', () => {
        // parsePageRanges reports the bad token and finds no indices; the
        // honest reading is "nothing matched", not "filter off".
        expect(filterByPageSpec([onPage('ii')], 'xcvii', mixed)).toEqual([]);
    });
});

describe('applyFilter', () => {
    it('applies the plain filter and the page range together', () => {
        const items = [
            onPage('ii', { status: 'done' }),
            onPage('iii'),
            onPage('2'),
            item({ title: 'Book note' }),
        ];

        const kept = applyFilter(items, { ...emptyFilter(), pageSpec: 'i-v' }, mixed);

        expect(kept.map((i) => i.target.page)).toEqual(['side-iii']);
    });
});

describe('sortForDisplay', () => {
    it('puts the book first, then pages in book order, then sections', () => {
        const items = [
            onPage('2'),
            item({ target: { scope: 'section', page: null, section: 'ch-1', element_ids: [] } }),
            onPage('ii'),
            item({ title: 'Book note' }),
        ];

        const sorted = sortForDisplay(items, mixed);

        expect(sorted.map((i) => i.target.scope)).toEqual(['book', 'page', 'page', 'section']);
        expect(sorted[1].target.page).toBe('side-ii');
        expect(sorted[2].target.page).toBe('side-2');
    });

    it('puts open items before done ones on the same page', () => {
        const done = onPage('ii', { status: 'done' });
        const open = onPage('ii');

        expect(sortForDisplay([done, open], mixed).map((i) => i.id)).toEqual([open.id, done.id]);
    });

    it('puts the newest first, and falls back to the id within one batch', () => {
        // A batch filed in one call shares a timestamp to the second.
        const first = onPage('ii', { created_at: '2026-12-12T09:00:00Z' });
        const second = onPage('ii', { created_at: '2026-12-12T09:00:00Z' });
        const older = onPage('ii', { created_at: '2026-12-01T09:00:00Z' });

        const sorted = sortForDisplay([older, first, second], mixed);

        expect(sorted.map((i) => i.id)).toEqual([second.id, first.id, older.id]);
    });

    it('keeps an item whose page is gone, after every page that is not', () => {
        const orphan = onPage('deleted');
        const real = onPage('2');

        expect(sortForDisplay([orphan, real], mixed).map((i) => i.target.page))
            .toEqual(['side-2', 'side-deleted']);
    });

    it('does not disturb the array it was given', () => {
        const items = [onPage('2'), item()];
        const before = items.map((i) => i.id);

        sortForDisplay(items, mixed);

        expect(items.map((i) => i.id)).toEqual(before);
    });
});

describe('counting', () => {
    it('counts what is open, and what is open and waiting on somebody', () => {
        const items = [
            item(),
            item({ audience: 'agent' }),
            item({ audience: 'agent', status: 'done' }),
            item({ status: 'done' }),
        ];

        expect(openCount(items)).toBe(2);
        expect(openCountFor(items, 'agent')).toBe(1);
        expect(openCountFor(items, 'human')).toBe(0);
    });
});

describe('formatWhen', () => {
    const now = new Date('2026-12-12T12:00:00Z');

    it('reads as a relative time while that is the useful reading', () => {
        expect(formatWhen('2026-12-12T11:59:30Z', now)).toBe('just now');
        expect(formatWhen('2026-12-12T11:30:00Z', now)).toBe('30 min ago');
        expect(formatWhen('2026-12-12T09:00:00Z', now)).toBe('3 h ago');
        expect(formatWhen('2026-12-09T12:00:00Z', now)).toBe('3 d ago');
    });

    it('falls back to a date once relative stops being useful', () => {
        expect(formatWhen('2026-10-01T12:00:00Z', now)).toContain('2026');
    });

    it('hands back whatever it was given rather than showing Invalid Date', () => {
        expect(formatWhen('not a timestamp', now)).toBe('not a timestamp');
    });
});


describe('pageQueue', () => {
    it('keeps only what a navigator can actually go to', () => {
        // Book scope points at no page, and a page the book no longer holds
        // cannot be navigated to. Both still show on the Work page.
        const items = [
            item({ title: 'Book note' }),
            onPage('ii'),
            onPage('deleted'),
            item({ target: { scope: 'section', page: null, section: 'ch-1', element_ids: [] } }),
        ];

        expect(pageQueue(items, mixed).map((entry) => entry.item.target.page))
            .toEqual(['side-ii']);
    });

    it('walks the book in order and carries the page index to navigate with', () => {
        const queue = pageQueue([onPage('2'), onPage('i'), onPage('iv')], mixed);

        expect(queue.map((entry) => entry.pageIndex)).toEqual([0, 3, 6]);
    });

    it('agrees with the Work page about the order within one page', () => {
        const older = onPage('ii', { created_at: '2026-12-01T09:00:00Z' });
        const newer = onPage('ii', { created_at: '2026-12-12T09:00:00Z' });

        expect(pageQueue([older, newer], mixed).map((entry) => entry.item.id))
            .toEqual(sortForDisplay([older, newer], mixed).map((i) => i.id));
    });

    it('collapses several items on one page to a single stop', () => {
        const queue = pageQueue([onPage('ii'), onPage('ii'), onPage('2')], mixed);

        expect(queuePages(queue)).toEqual([1, 6]);
    });
});

describe('stepToPageWithWork', () => {
    const stops = [1, 5, 9];

    it('finds the next and the previous stop from where you stand', () => {
        expect(stepToPageWithWork(stops, 1, 1)).toBe(5);
        expect(stepToPageWithWork(stops, 5, -1)).toBe(1);
    });

    it('steps from a page with no work of its own', () => {
        expect(stepToPageWithWork(stops, 3, 1)).toBe(5);
        expect(stepToPageWithWork(stops, 3, -1)).toBe(1);
    });

    it('stops at the ends rather than wrapping round the book', () => {
        expect(stepToPageWithWork(stops, 9, 1)).toBeNull();
        expect(stepToPageWithWork(stops, 1, -1)).toBeNull();
    });

    it('works before the user has picked a page at all', () => {
        expect(stepToPageWithWork(stops, null, 1)).toBe(1);
        expect(stepToPageWithWork(stops, null, -1)).toBe(9);
    });

    it('has nowhere to go when there is no work', () => {
        expect(stepToPageWithWork([], null, 1)).toBeNull();
        expect(stepToPageWithWork([], 3, -1)).toBeNull();
    });
});


describe('entryAfter', () => {
    const queue = pageQueue([onPage('ii'), onPage('2'), onPage('4')], mixed);

    it('hands back the next item, so Done can move the user on', () => {
        expect(entryAfter(queue, queue[0].item.id)?.item.id).toBe(queue[1].item.id);
        expect(entryAfter(queue, queue[0].item.id)?.pageIndex).toBe(queue[1].pageIndex);
    });

    it('counts two items on one page as two stops, unlike the arrows', () => {
        const sharing = pageQueue([onPage('ii'), onPage('ii')], mixed);

        expect(entryAfter(sharing, sharing[0].item.id)?.item.id).toBe(sharing[1].item.id);
        expect(queuePages(sharing)).toEqual([1]);
    });

    it('stops at the end rather than wrapping round the book', () => {
        expect(entryAfter(queue, queue[queue.length - 1].item.id)).toBeNull();
    });

    it('answers null for an item the queue does not hold', () => {
        expect(entryAfter(queue, 'wi-nowhere')).toBeNull();
        expect(entryAfter([], 'wi-1')).toBeNull();
    });
});
