/**
 * When editing multiple fields simultaneously, the user must be presented those multiple values as simple as possible.
 *
 * The properties pane edits whatever the section table has selected, so every
 * field it shows has to answer for thirty sections at once. There are only two
 * answers worth giving:
 *
 *   commonValue(['IV', 'IV'])            -> 'IV'      -- they agree, show it
 *   commonValue(['IV', 'V'])             -> null      -- they do not
 *   elideValues(['The King', 'IX', 'Epilogue'])
 *                                        -> 'The King | … | Epilogue'
 *
 * The elided form is for reading, never for editing: it is not a value any
 * section holds, so it belongs in a placeholder and not in a box someone can
 * type into. That division is the whole reason these are two functions rather
 * than one that returns display text.
 *
 * Both are pure and take the values in book order, which is the order the
 * elision quotes its ends from -- `first | … | last` means the first and last
 * of the *pick*, not the alphabetically outermost.
 */

/** Between the ends of an elided list. Spaced, since the values contain spaces. */
const ELLIPSIS = ' | … | ';

/** Between the two ends of a pick of exactly two. */
const JOIN = ' | ';

/** How a value that was never set is written where others have one. */
const UNSET = '—';

/**
 * The one value they all carry, or null where they differ.
 *
 * Null for an empty pick as well: nothing is not a value either, and a caller
 * with no rows has an empty pane to show rather than a field to fill.
 */
export function commonValue(values: readonly string[]): string | null {
    if (!values.length) return null;
    const first = values[0];
    return values.every(value => value === first) ? first : null;
}

/**
 * The pick's values as one line: the ends, with the middle elided.
 *
 * Distinct values only, in the order they first appear -- a pick of twenty
 * chapters with two titles between them reads as those two titles, which says
 * more than quoting the first and last copies of them would. An unset value
 * among set ones shows as an em dash, so a field that is missing somewhere in
 * the pick says so.
 */
export function elideValues(values: readonly string[]): string {
    const distinct = [...new Set(values)].map(value => value === '' ? UNSET : value);
    if (distinct.length <= 1) return distinct[0] ?? '';
    if (distinct.length === 2) return distinct.join(JOIN);
    return `${distinct[0]}${ELLIPSIS}${distinct[distinct.length - 1]}`;
}

/**
 * What to show for a read-only field: the shared value, or the elided ends.
 *
 * For the facts the pane shows and never offers -- `path_full`, the page a
 * headline sits on -- where there is no box to keep a composite out of.
 */
export function describeValues(values: readonly string[]): string {
    if (!values.length) return UNSET;
    const common = commonValue(values);
    if (common !== null) return common === '' ? UNSET : common;
    return elideValues(values);
}
