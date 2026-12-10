/**
 * Page-range specs: the comma-separated page lists the user types and reads.
 *
 * A page has two names (see `mcp/pages.rs` on the server): the *stem* every
 * route and hOCR path uses, and the *printed* name the reader sees on the
 * scan. These functions speak printed names, because that is what a person
 * looking at a book has in front of them -- and printed names are not
 * numbers: front matter runs `i, ii, ... ix`, an appendix runs `A-1, A-2`.
 *
 * So nothing here does arithmetic on names. Book order is the page's position
 * in the page database (`Page.index`), and a range means "every page between
 * these two, in book order".
 *
 *   parsePageRanges("1-4, 88-100", order)   -> every index in those two spans
 *   parsePageRanges("i-x, A-2 - B-5", order) -> likewise, across naming schemes
 *   formatPageRanges([3,4,5,6,7,8,87,199])  -> "4-9, 88, 200"
 *
 * ## The dash is ambiguous, and that is the whole difficulty
 *
 * A page name may itself contain a dash (`A-2`, `prolog-5`), so `-` is both a
 * range operator and an ordinary character. Each comma-separated token is
 * resolved in this order:
 *
 *   1. The whole trimmed token as one page name. This is what makes a bare
 *      `A-2` mean one page rather than a broken range.
 *   2. Failing that, each dash in the token tried as the range operator --
 *      dashes with whitespace beside them first, which is what makes
 *      `A-2 - B-5` mean the span from `A-2` to `B-5`. The first split whose
 *      two halves both name a page wins.
 *   3. Failing that, an error naming the token. Every other token still parses.
 *
 * `formatPageRanges` is the inverse, and writes a *spaced* ` - ` whenever an
 * endpoint's own name contains a dash, so its output always parses back to the
 * set it came from. That round trip is the contract; the tests pin it.
 *
 * Lookup is exact first, then case-insensitive -- so `I-X` finds `i-x` -- but
 * only where the case-folded name is unambiguous. Two pages differing just by
 * case are never guessed between.
 *
 * NOTE: the server will want this pair too (MCP tools that take page sets are
 * the obvious caller, and nothing in `Apps/AetherGraph/src` does it today).
 * The rules above are stated to be ported, not re-invented.
 */

import type { Page } from '../types';

/** Characters accepted as the range operator. Hyphen, en dash, em dash. */
const DASHES = '-–—';

/** The en dash used when writing a range for a human to read. */
export const RANGE_DASH = '–';

/** Book order, looked up both ways. Build it once, pass it around. */
export interface PageOrder {
    /** Book position of a printed page name, or undefined if no page has it. */
    indexOf(name: string): number | undefined;
    /** The printed name at a book position, or undefined if there is none. */
    nameAt(index: number): string | undefined;
}

/**
 * Build a {@link PageOrder} from a page database's pages.
 *
 * `Page.index` is the authority on book position -- the server reassigns it
 * from array order after every mutation (`storage.rs` `reindex()`).
 */
export function buildPageOrder(pages: Page[]): PageOrder {
    const byName = new Map<string, number>();
    const byIndex = new Map<number, string>();
    // Case-folded names, with ambiguous ones struck out rather than guessed at.
    const folded = new Map<string, number | null>();

    for (const page of pages) {
        const name = (page.name ?? '').trim();
        if (!name) continue;
        if (!byName.has(name)) byName.set(name, page.index);
        if (!byIndex.has(page.index)) byIndex.set(page.index, name);

        const key = name.toLowerCase();
        if (!folded.has(key)) {
            folded.set(key, page.index);
        } else if (folded.get(key) !== page.index) {
            folded.set(key, null);
        }
    }

    return {
        indexOf(name: string): number | undefined {
            const trimmed = name.trim();
            if (!trimmed) return undefined;
            const exact = byName.get(trimmed);
            if (exact !== undefined) return exact;
            const loose = folded.get(trimmed.toLowerCase());
            return loose === null || loose === undefined ? undefined : loose;
        },
        nameAt(index: number): string | undefined {
            return byIndex.get(index);
        },
    };
}

/** What {@link parsePageRanges} made of a spec. */
export interface ParsedPageRanges {
    /** Book positions the spec names: sorted ascending, no duplicates. */
    indices: number[];
    /** One message per token that named no page. The rest still parsed. */
    errors: string[];
}

/**
 * Parse a comma-separated page-range spec into book positions.
 *
 * An empty or whitespace-only spec yields no indices and no errors -- it is
 * "nothing asked for", not "nothing found".
 */
export function parsePageRanges(spec: string, order: PageOrder): ParsedPageRanges {
    const found = new Set<number>();
    const errors: string[] = [];

    for (const raw of spec.split(',')) {
        const token = raw.trim();
        if (!token) continue;

        const span = resolveToken(token, order);
        if (!span) {
            errors.push(`No page named "${token}"`);
            continue;
        }
        const [from, to] = span[0] <= span[1] ? span : [span[1], span[0]];
        for (let i = from; i <= to; i++) found.add(i);
    }

    return { indices: [...found].sort((a, b) => a - b), errors };
}

/** One token to a closed span of book positions, or null if it names nothing. */
function resolveToken(token: string, order: PageOrder): [number, number] | null {
    // 1. The whole token as a page name -- `A-2` is one page, not a range.
    const whole = order.indexOf(token);
    if (whole !== undefined) return [whole, whole];

    // 2. Each dash as the range operator, spaced dashes first.
    const spaced: number[] = [];
    const bare: number[] = [];
    for (let i = 0; i < token.length; i++) {
        if (!DASHES.includes(token[i])) continue;
        const padded = /\s/.test(token[i - 1] ?? '') || /\s/.test(token[i + 1] ?? '');
        (padded ? spaced : bare).push(i);
    }

    for (const i of [...spaced, ...bare]) {
        const left = order.indexOf(token.slice(0, i));
        if (left === undefined) continue;
        const right = order.indexOf(token.slice(i + 1));
        if (right === undefined) continue;
        return [left, right];
    }

    // 3. Nothing.
    return null;
}

/**
 * Condense book positions back into the shortest spec that names them.
 *
 * Runs of consecutive positions become ranges, so `3,4,5,6,7,8,87,199` reads
 * back as `4-9, 88, 200`. A position with no page is skipped -- it cannot be
 * named, so it cannot be written.
 *
 * Ranges whose endpoint names contain a dash are written spaced (`A-2 - B-5`)
 * so that {@link parsePageRanges} recovers exactly this set.
 */
export function formatPageRanges(indices: Iterable<number>, order: PageOrder): string {
    const sorted = [...new Set(indices)].sort((a, b) => a - b);
    const parts: string[] = [];

    let run: number[] = [];
    const flush = () => {
        if (!run.length) return;
        const first = order.nameAt(run[0]);
        const last = order.nameAt(run[run.length - 1]);
        if (first !== undefined && last !== undefined) {
            if (run.length === 1) {
                parts.push(first);
            } else {
                const dashed = hasDash(first) || hasDash(last);
                parts.push(dashed ? `${first} - ${last}` : `${first}-${last}`);
            }
        }
        run = [];
    };

    for (const index of sorted) {
        if (order.nameAt(index) === undefined) continue;
        if (run.length && index !== run[run.length - 1] + 1) flush();
        run.push(index);
    }
    flush();

    return parts.join(', ');
}

/**
 * Describe a set of pages for a tool panel: how many, and which.
 *
 * A count alone says nothing about the gaps an even/odd filter leaves, and the
 * first and last names alone say nothing about them either, so the body of this
 * is {@link formatPageRanges} -- which means what it prints can be typed
 * straight back into a range field.
 *
 * Unnamed pages are called out rather than quietly dropped. They have no
 * position in the page order, so they cannot appear in a spec at all; the
 * server skips them for the same reason, since the structure database is keyed
 * by page name. A line that silently described twenty pages as five would be
 * worse than no line.
 */
export function describeSelection(pages: Page[], selection: Page[]): string {
    if (!selection.length) return 'No pages selected';

    const spec = formatPageRanges(selection.map((page) => page.index), buildPageOrder(pages));
    const unnamed = selection.filter((page) => !(page.name ?? '').trim()).length;
    const count = `${selection.length} page${selection.length === 1 ? '' : 's'}`;

    const head = spec ? `${count}: ${spec}` : count;
    if (!unnamed) return head;
    return `${head} — ${unnamed} unnamed, will be skipped`;
}

function hasDash(name: string): boolean {
    return [...name].some((char) => DASHES.includes(char));
}

/** A range written for a human to read: `vii – xvi`, or just `vii` for one page. */
export function describeSpan(first: string, last: string): string {
    return first === last ? first : `${first} ${RANGE_DASH} ${last}`;
}
