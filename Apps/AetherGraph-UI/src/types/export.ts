/**
 * What the Bindery reads, and what exporting a book gives back.
 *
 * One step further out than Compile mode's types. Those describe a section
 * being read out of its pages; these describe whole books being assembled out
 * of sections that were already compiled. Nothing here is edited by hand, and
 * nothing here is derived on the fly either: an export reads the files the
 * Codex wrote and writes files of its own, outside the project.
 */

/** The formats the Bindery can write. Both the URL segment and the folder. */
export type ExportMode = 'markdown-single' | 'markdown-sections';

/**
 * One section of the book, as the Bindery's table lists it.
 *
 * Flat, with `depth` to indent by, in the order the book reads. The three
 * states a row can be in are what the screen is for: compiled, carrying content
 * that has not been compiled, or carrying no content at all.
 */
export interface SpineRow {
    path_full: string;
    /** 0 for a top-level section. */
    depth: number;
    title: string;
    /** This section's own children, which is what a sectioned export links to. */
    children: string[];
    /** Whether there is a compilation on disk. */
    compiled: boolean;
    /** Whether the section carries content at all. A parent may not. */
    mapped: boolean;
    /** Whether the compilation is older than the mapping it was made from. */
    stale: boolean;
    images: number;
}

/**
 * What one export wrote, and what it could not.
 *
 * `written_to` is a full path rather than one from the project folder down:
 * exports land outside every project, so a relative path would not find them.
 */
export interface ExportReport {
    mode: ExportMode;
    written_to: string;
    files: number;
    images: number;
    sections: number;
    /** Sections whose heading is in the export but whose text is not. */
    missing?: string[];
    /** Sections compiled before the last edit to their pages or the tree. */
    stale?: string[];
    /** Sections that hold no content, and so can never be compiled. */
    empty?: string[];
    /** Pictures that could not be copied, each with its reason. */
    problems?: string[];
}
