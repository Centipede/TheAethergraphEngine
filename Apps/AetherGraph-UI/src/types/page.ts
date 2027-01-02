/**
 * What the user marked a region as, in Hint mode.
 *
 * All five are whited out before recognition. `box` is the one that puts
 * something back: its region is recognised on its own, as a page is, so a line
 * of the surrounding column cannot run through it.
 *
 * `box` was called `block` until it was found to clash with an hOCR block. The
 * server reads the old spelling and writes the new one, so nothing here needs to
 * know about it.
 */
export type HintType = 'dropcap' | 'image' | 'callout' | 'garbage' | 'box';

export interface Hint {
    type: HintType;
    letter?: string;
    area: PixelRect;
}

export interface Page {
    index: number;
    name: string;
    scan: string;
    scan_width: number;
    scan_height: number;
    thumb: string;
    thumb_width: number;
    thumb_height: number;
    batch: number;
    import_order: number;
    crop_edges: CropEdges;
    hints?: Hint[];

    /**
     * Where this page came from, when it was rasterised out of a PDF. Absent
     * on a page uploaded as a scan, which is the normal case. Without these
     * there is no way back to the PDF to take its text later.
     */
    pdf_source?: string;
    /** Zero-based page index within that PDF. */
    pdf_page?: number;
    /** The resolution the scan was actually rendered at. */
    pdf_dpi?: number;
}

export interface PageDb {
    pages: Page[];
    next_batch: number;
}

/**
 * Crop margins: scan pixels measured *inwards* from each edge of the scan.
 * These are insets, not coordinates -- `right: 100` means 100px in from the
 * right-hand edge. Use `cropEdgesToRect()` to turn them into a `PixelRect`.
 */
export interface CropEdges {
    left:   number;  // scan pixels in from the left edge
    top:    number;  // scan pixels in from the top edge
    right:  number;  // scan pixels in from the right edge
    bottom: number;  // scan pixels in from the bottom edge
}

/** Absolute scan-pixel coordinates of a rectangle's edges. */
export interface PixelRect {
    left:   number;  // scan-space x of the left edge
    top:    number;  // scan-space y of the top edge
    right:  number;  // scan-space x of the right edge
    bottom: number;  // scan-space y of the bottom edge
}

export type ZoomMode = 'NoZoom' | 'CropRegion' | 'PageBBox' | 'Custom';

export type ZoomRequest =
    | { mode: 'NoZoom' }
    | { mode: 'CropRegion'; margin: number }
    | { mode: 'PageBBox'; margin: number }
    | { mode: 'Custom'; area: PixelRect };

