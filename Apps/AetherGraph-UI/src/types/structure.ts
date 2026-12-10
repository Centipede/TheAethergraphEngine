export interface SectionHeadline {
    page: string;
    block_id: string;
}

export type SubsectionType = 'sections' | 'flows';

export type SectionKind =
    | 'part'
    | 'chapter'
    | 'section'
    | 'subsection'
    | 'subsubsection'
    | 'subsubsubsection'
    | 'subsubsubsubsection';

export interface Section {
    path_id: string;
    kind: SectionKind;
    title: string;
    is_linked: boolean;
    is_orphaned: boolean;
    is_suggested: boolean;
    headline: SectionHeadline | null;
    subsection_type: SubsectionType;
    subsections: Section[];
}

export interface Headline {
    page: string;
    block_id: string;
    is_linked: boolean;
    /**
     * The heading level, copied from the hOCR block the row points at.
     *
     * Null for rows written before the field existed; Assist mode's
     * "Inject headlines" fills them in. Treat null as "not known", never as a
     * level -- see `admitsKind` in `utils/sectionKinds.ts`.
     */
    kind: SectionKind | null;
}

export interface StructureDb {
    sections: Section[];
    headlines: Headline[];
}
