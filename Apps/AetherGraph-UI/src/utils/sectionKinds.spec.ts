import { describe, expect, it } from 'vitest';
import type { SectionKind } from '../types';
import {
    SECTION_KINDS,
    UNKNOWN_KIND,
    admitsKind,
    kindFilterKey,
    sectionKindLabel,
    type KindFilterKey,
} from './sectionKinds';

function filter(...keys: KindFilterKey[]): Set<KindFilterKey> {
    return new Set(keys);
}

describe('SECTION_KINDS', () => {
    it('lists the seven levels outermost first', () => {
        expect(SECTION_KINDS.map((option) => option.kind)).toEqual([
            'part',
            'chapter',
            'section',
            'subsection',
            'subsubsection',
            'subsubsubsection',
            'subsubsubsubsection',
        ]);
    });

    it('labels them the way the editor does', () => {
        // These are the labels on EditMode's block-kind buttons. A level marked
        // as H2 there has to read as H2 here, or the sidebar is describing a
        // different book from the one the user marked up.
        expect(SECTION_KINDS.map((option) => option.label)).toEqual([
            'Part',
            'H1',
            'H2',
            'H3',
            'H4',
            'H5',
            'H6',
        ]);
    });
});

describe('sectionKindLabel', () => {
    it('shortens the long names the database stores', () => {
        expect(sectionKindLabel('chapter')).toBe('H1');
        expect(sectionKindLabel('subsubsubsubsection')).toBe('H6');
    });

    it('marks a row whose level is not known', () => {
        expect(sectionKindLabel(null)).toBe('?');
    });

    it('falls back to the raw value rather than showing nothing', () => {
        // A level this build does not know about should still be legible.
        expect(sectionKindLabel('interlude' as SectionKind)).toBe('interlude');
    });
});

describe('kindFilterKey', () => {
    it('names the absence of a level', () => {
        expect(kindFilterKey(null)).toBe(UNKNOWN_KIND);
        expect(kindFilterKey('part')).toBe('part');
    });
});

describe('admitsKind', () => {
    it('admits everything when no filter is set', () => {
        expect(admitsKind(null, 'part')).toBe(true);
        expect(admitsKind(null, null)).toBe(true);
    });

    it('admits only the chosen levels', () => {
        const chosen = filter('part', 'chapter');
        expect(admitsKind(chosen, 'part')).toBe(true);
        expect(admitsKind(chosen, 'chapter')).toBe(true);
        expect(admitsKind(chosen, 'section')).toBe(false);
    });

    it('hides a row of unknown level unless unknown is chosen', () => {
        expect(admitsKind(filter('part'), null)).toBe(false);
        expect(admitsKind(filter(UNKNOWN_KIND), null)).toBe(true);
    });

    it('does not admit a known level just because unknown is chosen', () => {
        expect(admitsKind(filter(UNKNOWN_KIND), 'part')).toBe(false);
    });

    it('admits nothing for an empty set, which is not the same as no filter', () => {
        // Turning every level off is a thing the user can ask for, and the
        // answer is an empty list -- not a silent reset to everything.
        expect(admitsKind(filter(), 'part')).toBe(false);
        expect(admitsKind(filter(), null)).toBe(false);
    });
});
