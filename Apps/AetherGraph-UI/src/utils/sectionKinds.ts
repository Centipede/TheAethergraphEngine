/**
 * The seven heading levels, named as the editor names them.
 *
 * The structure database speaks the long names -- `chapter`, `subsubsection` --
 * because that is what the hOCR classes are, but nobody reading an outline
 * wants to tell `subsubsubsection` from `subsubsubsubsection` at a glance. The
 * short labels here are the ones from `BLOCK_KINDS` in `folios/EditMode.vue`,
 * so the level a block was given in the editor is the level the sidebar names.
 *
 * `Part` stands apart from the H-numbers deliberately: it is not "H0", it is a
 * division above the chapter level that many books do not use at all.
 */
import type { SectionKind } from '../types';

export interface SectionKindOption {
    kind: SectionKind;
    label: string;
}

/** In book order, outermost first. */
export const SECTION_KINDS: SectionKindOption[] = [
    { kind: 'part', label: 'Part' },
    { kind: 'chapter', label: 'H1' },
    { kind: 'section', label: 'H2' },
    { kind: 'subsection', label: 'H3' },
    { kind: 'subsubsection', label: 'H4' },
    { kind: 'subsubsubsection', label: 'H5' },
    { kind: 'subsubsubsubsection', label: 'H6' },
];

/**
 * The key a filter uses for a row whose level is not known.
 *
 * A row written before `Headline.kind` existed has no level until a reconcile
 * fills it in. Those rows are real headlines and must stay reachable, so they
 * get a key of their own rather than being quietly lumped in with a level they
 * might not be.
 */
export const UNKNOWN_KIND = 'unknown';

export type KindFilterKey = SectionKind | typeof UNKNOWN_KIND;

const LABELS: Record<string, string> = Object.fromEntries(
    SECTION_KINDS.map((option) => [option.kind, option.label]),
);

/** The short label for a level, or `?` when there is none. */
export function sectionKindLabel(kind: SectionKind | null): string {
    if (kind === null) return '?';
    return LABELS[kind] ?? kind;
}

/** The filter key for a level, which is what an unknown level needs a name for. */
export function kindFilterKey(kind: SectionKind | null): KindFilterKey {
    return kind ?? UNKNOWN_KIND;
}

/**
 * Whether a level filter admits a row.
 *
 * `null` means every level: the control's resting state, and the reason an
 * untouched filter costs nothing. An empty set admits nothing, which is a
 * legitimate thing for the user to have asked for -- it is not the same as no
 * filter, and must not be treated as one.
 */
export function admitsKind(
    selected: Set<KindFilterKey> | null,
    kind: SectionKind | null,
): boolean {
    if (selected === null) return true;
    return selected.has(kindFilterKey(kind));
}
