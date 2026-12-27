/**
 * What Compile mode reads, and what compiling a section gives back.
 *
 * Derived data, all of it. The authorities are the pages and the section tree;
 * `section_map` derives the mapping from those two and `section_compile` reads
 * the words back out of the pages the mapping names. Nothing on this screen is
 * edited by hand — the one thing it writes is the compiled output, and that is
 * derived too.
 */

/** One section's mapping, as the tree lists it. */
export interface MappingSummary {
    path_full: string;
    /** Logical blocks: paragraphs after joining, not hOCR blocks. */
    content_blocks: number;
    /** The pages this section draws on, in the order it reads them. */
    pages: string[];
}

/**
 * One run of hOCR blocks inside a logical block: the blocks of one page.
 *
 * A paragraph that crosses a page turn has two of these, which is the whole
 * reason the mapping exists — and the reason they stay on screen beside the
 * text, since what is being checked here is which blocks made the paragraph.
 */
export interface CompiledRun {
    page: string;
    textblocks: string[];
    /**
     * Block ids the mapping names that the page no longer holds. Absent when
     * there are none.
     *
     * It means the mapping is behind its pages — a sweep that has not run, or
     * one that failed — rather than that the text is wrong.
     */
    missing?: string[];
}

export type ContentKind = 'paragraph' | 'heading' | 'image' | 'table' | 'list';

/** What the hOCR calls a block, where {@link ContentKind} collapses headings. */
export type HocrBlockKind =
    | 'paragraph'
    | 'part'
    | 'chapter'
    | 'section'
    | 'subsection'
    | 'subsubsection'
    | 'subsubsubsection'
    | 'subsubsubsubsection'
    | 'image'
    | 'table'
    | 'list';

/** One logical block: a paragraph, a heading, an image. */
export interface CompiledBlock {
    type: ContentKind;
    /** The heading kind the hOCR says, which decides its Markdown level. */
    hocr_kind: HocrBlockKind;
    runs: CompiledRun[];
    /** The words, joined across the blocks and across the page turn. */
    text: string;
}

/** A section as it would read. */
export interface CompiledSection {
    book_mn: string;
    path_full: string;
    blocks: CompiledBlock[];
    pages: string[];
    /** Pages the mapping names that the book has no readable hOCR for. */
    unreadable_pages?: string[];
}

/**
 * What one compile wrote.
 *
 * The Markdown comes back with it so the screen can show what it just wrote
 * without reading the file again; the file itself stays in the project, which
 * is where the next pass over it will look.
 */
export interface CompileReport {
    path_full: string;
    markdown: string;
    /** Where it went, from the project folder down. */
    written_to: string;
    blocks: number;
    images_written: number;
    /** Pictures it could not cut, each with the reason. */
    image_problems?: string[];
    unreadable_pages?: string[];
}
