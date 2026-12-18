/**
 * Work-item metadata, filtering and ordering.
 *
 * Pure functions on purpose. The Work page uses them today, and the
 * WorkItems side panel -- filterable, condensed, with previous/next arrows --
 * is meant to use these same ones rather than grow a second set that drifts.
 * That is also why the page filter here speaks the printed page-range specs
 * from `pageRanges.ts` instead of taking a list of stems.
 */

import type { Page } from '../types';
import type {
    Audience,
    Worker,
    WorkItem,
    WorkItemKind,
    WorkScope,
    WorkStatus,
} from '../types/worknotes';
import { buildPageOrder, parsePageRanges } from './pageRanges';

/** What one kind of work item is, and how the interface should treat it. */
export interface WorkItemKindMeta {
    kind: WorkItemKind;
    /** What it is called in the interface. */
    label: string;
    /** One line saying what it is for, shown when picking a kind. */
    hint: string;
    /** A Shoelace (Bootstrap) icon name. */
    icon: string;
    /** The scopes this kind is allowed at. Mirrors `WorkItemKind::allows_scope`. */
    scopes: WorkScope[];
    /** Whether it is meaningless without element ids. */
    requiresIds: boolean;
    /** What its element ids are, for the field's label. Null when it takes none. */
    idsLabel: string | null;
}

/**
 * The whole vocabulary, in the order it should be offered.
 *
 * Deliberately small. The server holds the same five in `WorkItemKind` and
 * enforces the scope and id rules; this is the interface's half of that.
 */
export const WORK_ITEM_KINDS: WorkItemKindMeta[] = [
    {
        kind: 'note',
        label: 'Note',
        hint: 'A reminder for whoever comes back to this — yourself included.',
        icon: 'sticky',
        scopes: ['book', 'page', 'section'],
        requiresIds: false,
        idsLabel: null,
    },
    {
        kind: 'message',
        label: 'Message',
        hint: 'Something for the other worker to read and acknowledge.',
        icon: 'chat-left-text',
        scopes: ['book', 'page', 'section'],
        requiresIds: false,
        idsLabel: null,
    },
    {
        kind: 'rescan',
        label: 'Rescan',
        hint: 'This page, or these areas of it, wants scanning again.',
        icon: 'arrow-repeat',
        scopes: ['page'],
        requiresIds: false,
        idsLabel: 'CAREAs to rescan (leave empty for the whole page)',
    },
    {
        kind: 'fix_hocr',
        label: 'Fix markup',
        hint: 'The hOCR here is wrong, and the body says how.',
        icon: 'bounding-box',
        scopes: ['page'],
        requiresIds: true,
        idsLabel: 'CAREA, block, line or word ids',
    },
    {
        kind: 'interpret_word',
        label: 'Read this word',
        hint: 'A word nobody could read. The answer goes in the replies.',
        icon: 'question-circle',
        scopes: ['page'],
        requiresIds: true,
        idsLabel: 'Word ids',
    },
];

const BY_KIND = new Map(WORK_ITEM_KINDS.map((meta) => [meta.kind, meta]));

export function kindMeta(kind: WorkItemKind): WorkItemKindMeta {
    const meta = BY_KIND.get(kind);
    if (meta) return meta;
    // A kind written by a newer server than this build. Show it rather than
    // dropping the item: an item nobody can see is worse than an ugly one.
    return {
        kind,
        label: String(kind),
        hint: '',
        icon: 'question-circle',
        scopes: ['book', 'page', 'section'],
        requiresIds: false,
        idsLabel: null,
    };
}

/** The kinds that may be filed at a given scope. */
export function kindsForScope(scope: WorkScope): WorkItemKindMeta[] {
    return WORK_ITEM_KINDS.filter((meta) => meta.scopes.includes(scope));
}

export const SCOPE_LABELS: Record<WorkScope, string> = {
    book: 'Book',
    page: 'Page',
    section: 'Section',
};

export const AUDIENCE_LABELS: Record<Audience, string> = {
    human: 'For me',
    agent: 'For the AI',
    anyone: 'For anyone',
};

export const AUTHOR_LABELS: Record<Worker, string> = {
    human: 'By me',
    agent: 'By the AI',
};

/** A scan's stem: `side-011.jpg` -> `side-011`. */
export function stemOfScan(scan: string): string {
    return scan.replace(/\.[^.]+$/, '');
}

export interface WorkFilter {
    /** `all` keeps both open and done. */
    status: WorkStatus | 'all';
    /** Empty means every kind. */
    kinds: WorkItemKind[];
    /** Empty means every scope. */
    scopes: WorkScope[];
    /** `all` keeps every audience. */
    audience: Audience | 'all';
    /**
     * Who wrote it. `all` keeps both.
     *
     * Worth having beside `audience`: "what did the AI leave me" and "what did
     * I ask the AI for" are different questions, and the answer to the second
     * is an item I wrote, addressed to it.
     */
    author: Worker | 'all';
    /** Matched against title, body, excerpt, replies and the item's id. */
    text: string;
    /** A printed page-range spec, e.g. `i-x, 11-14`. Empty means every page. */
    pageSpec: string;
}

export function emptyFilter(): WorkFilter {
    return {
        status: 'open',
        kinds: [],
        scopes: [],
        audience: 'all',
        author: 'all',
        text: '',
        pageSpec: '',
    };
}

function matchesText(item: WorkItem, needle: string): boolean {
    const haystack = [
        item.id,
        item.title,
        item.body ?? '',
        item.excerpt ?? '',
        ...item.target.element_ids,
        ...item.replies.map((reply) => reply.text),
    ]
        .join('\n')
        .toLowerCase();
    return haystack.includes(needle);
}

/** Everything about an item that can be judged without knowing the book. */
export function matchesFilter(item: WorkItem, filter: WorkFilter): boolean {
    if (filter.status !== 'all' && item.status !== filter.status) return false;
    if (filter.kinds.length && !filter.kinds.includes(item.kind)) return false;
    if (filter.scopes.length && !filter.scopes.includes(item.target.scope)) return false;
    if (filter.audience !== 'all' && item.audience !== filter.audience) return false;
    if (filter.author !== 'all' && item.author.by !== filter.author) return false;

    const needle = filter.text.trim().toLowerCase();
    if (needle && !matchesText(item, needle)) return false;

    return true;
}

/**
 * Keep the items whose page a spec names.
 *
 * The spec is in printed page names, because that is what somebody holding the
 * book has in front of them, while an item stores the stem -- so the pages are
 * what translate between the two. Items that are not about a page are kept
 * only when the spec is empty: a page filter is a question about pages, and a
 * book-level note is not an answer to it.
 *
 * An item whose stem matches no page in the book is dropped by a non-empty
 * spec and kept by an empty one, on the same reasoning: it cannot be said to
 * be in a range, but it has not been filtered out either.
 */
export function filterByPageSpec(items: WorkItem[], spec: string, pages: Page[]): WorkItem[] {
    if (!spec.trim()) return items;

    const order = buildPageOrder(pages);
    const { indices } = parsePageRanges(spec, order);
    const wanted = new Set(indices);

    const indexByStem = new Map(pages.map((page) => [stemOfScan(page.scan), page.index]));

    return items.filter((item) => {
        const stem = item.target.page;
        if (!stem) return false;
        const index = indexByStem.get(stem);
        return index !== undefined && wanted.has(index);
    });
}

/** Everything a filter can be applied with, in one call. */
export function applyFilter(items: WorkItem[], filter: WorkFilter, pages: Page[]): WorkItem[] {
    return filterByPageSpec(
        items.filter((item) => matchesFilter(item, filter)),
        filter.pageSpec,
        pages,
    );
}

/**
 * Display order: book first, then pages in book order, then sections.
 *
 * Within one place, open items come before done ones -- the queue is what the
 * user came for -- and newer before older, so an agent's last run is at the
 * top of its page rather than buried under a week of notes.
 *
 * A page the book no longer holds sorts after every page it does, rather than
 * vanishing. It is still somebody's note.
 */
export function sortForDisplay(items: WorkItem[], pages: Page[]): WorkItem[] {
    const indexByStem = new Map(pages.map((page) => [stemOfScan(page.scan), page.index]));

    const scopeRank: Record<WorkScope, number> = { book: 0, page: 1, section: 2 };
    const pageRank = (item: WorkItem): number => {
        const stem = item.target.page;
        if (!stem) return -1;
        const index = indexByStem.get(stem);
        return index === undefined ? Number.MAX_SAFE_INTEGER : index;
    };

    return [...items].sort((a, b) => {
        const byScope = scopeRank[a.target.scope] - scopeRank[b.target.scope];
        if (byScope !== 0) return byScope;

        const byPage = pageRank(a) - pageRank(b);
        if (byPage !== 0) return byPage;

        const bySection = (a.target.section ?? '').localeCompare(b.target.section ?? '');
        if (bySection !== 0) return bySection;

        const statusRank = (item: WorkItem) => (item.status === 'open' ? 0 : 1);
        const byStatus = statusRank(a) - statusRank(b);
        if (byStatus !== 0) return byStatus;

        // Newest first. Equal timestamps happen: a batch of items filed in one
        // call shares a timestamp, so fall back to the id, which rises.
        const byTime = b.created_at.localeCompare(a.created_at);
        if (byTime !== 0) return byTime;

        return numberOfId(b.id) - numberOfId(a.id);
    });
}

function numberOfId(id: string): number {
    const match = /(\d+)$/.exec(id);
    return match ? Number(match[1]) : 0;
}

export function openCount(items: WorkItem[]): number {
    return items.filter((item) => item.status === 'open').length;
}

/** How many open items are waiting on somebody in particular. */
export function openCountFor(items: WorkItem[], audience: Audience): number {
    return items.filter((item) => item.status === 'open' && item.audience === audience).length;
}

/**
 * A timestamp as something to read at a glance.
 *
 * Relative while that is the useful reading, then the date. Falls back to the
 * raw string rather than showing `Invalid Date` if a server ever writes
 * something unexpected.
 */
export function formatWhen(iso: string, now: Date = new Date()): string {
    const then = new Date(iso);
    if (Number.isNaN(then.getTime())) return iso;

    const seconds = Math.round((now.getTime() - then.getTime()) / 1000);
    if (seconds < 0) return then.toLocaleString();
    if (seconds < 60) return 'just now';

    const minutes = Math.round(seconds / 60);
    if (minutes < 60) return `${minutes} min ago`;

    const hours = Math.round(minutes / 60);
    if (hours < 24) return `${hours} h ago`;

    const days = Math.round(hours / 24);
    if (days <= 7) return `${days} d ago`;

    return then.toLocaleDateString();
}

/**
 * Which folio mode a page item wants.
 *
 * A rescan is settled in Recognise, where the OCR is run; everything else is
 * block and word work, which is Edit.
 */
export function folioRouteFor(kind: WorkItemKind): string {
    return kind === 'rescan' ? 'folios-recognise' : 'folios-edit';
}

/**
 * An item together with the page it sits on, in book order.
 *
 * The side panel is a navigation panel, so an item it lists has to be
 * somewhere to go. That rules out two things the Work page is happy to show:
 * items at book scope, which point at no page, and items whose page the book
 * no longer holds. Neither is an error and neither is hidden -- they are the
 * Work page's business, not a navigator's.
 */
export interface QueueEntry {
    item: WorkItem;
    /** The page's index in the page database, which is what navigates. */
    pageIndex: number;
}

/**
 * The page items, in the order the book would be worked.
 *
 * Pages ascending, and within a page the same order the Work page uses, so the
 * panel and the page agree about what "the next one" is.
 */
export function pageQueue(items: WorkItem[], pages: Page[]): QueueEntry[] {
    const indexByStem = new Map(pages.map((page) => [stemOfScan(page.scan), page.index]));

    const out: QueueEntry[] = [];
    for (const item of sortForDisplay(items, pages)) {
        if (item.target.scope !== 'page') continue;
        const stem = item.target.page;
        if (!stem) continue;
        const pageIndex = indexByStem.get(stem);
        if (pageIndex === undefined) continue;
        out.push({ item, pageIndex });
    }
    return out;
}

/**
 * The entry after a given item in a queue, or null when it is the last.
 *
 * What "the next one" means when an item is settled from the navigator: the
 * next item, not the next page, because two items on one page are two pieces
 * of work and the panel is walking the work. It does not wrap, for the same
 * reason the arrows do not -- being sent back to the front of the book reads
 * as a bug.
 *
 * An id the queue does not hold answers null rather than the first entry: the
 * caller asked where to go after something that is not here, and guessing
 * would move the user somewhere they never pointed at.
 */
export function entryAfter(queue: QueueEntry[], id: string): QueueEntry | null {
    const at = queue.findIndex((entry) => entry.item.id === id);
    if (at === -1) return null;
    return queue[at + 1] ?? null;
}

/** The distinct pages a queue touches, ascending. One entry per page. */
export function queuePages(queue: QueueEntry[]): number[] {
    return [...new Set(queue.map((entry) => entry.pageIndex))].sort((a, b) => a - b);
}

/**
 * The next page with work on it, in a given direction.
 *
 * Returns null when there is none, which is what disables the arrow. It does
 * not wrap: an arrow that quietly sends you back to the front of the book
 * reads as a bug the first time it happens, and the count beside the label
 * already says whether anything is left.
 *
 * From nowhere in particular (`current` null) it answers with the first page
 * forwards and the last one backwards, so both arrows work before the user has
 * picked a page.
 */
export function stepToPageWithWork(
    pagesWithWork: number[],
    current: number | null,
    delta: 1 | -1,
): number | null {
    if (!pagesWithWork.length) return null;

    if (current === null) {
        return delta === 1 ? pagesWithWork[0] : pagesWithWork[pagesWithWork.length - 1];
    }

    if (delta === 1) {
        return pagesWithWork.find((index) => index > current) ?? null;
    }
    const before = pagesWithWork.filter((index) => index < current);
    return before.length ? before[before.length - 1] : null;
}
