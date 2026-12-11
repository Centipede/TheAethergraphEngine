/** Rendered-image container format for PDF import. */
export type PdfImageFormat = 'png' | 'jpeg';

/**
 * Which renderer turns PDF pages into images.
 *
 * `hayro` is pure Rust and compiled into the server, so it always works -- but
 * it cannot read a PDF's own text layer. `pdfium` needs its shared library
 * installed and is the only one that can. `microservice` is reserved and not
 * implemented.
 */
export type PdfRenderBackend = 'hayro' | 'pdfium' | 'microservice';

export interface PdfSettings {
    backend: PdfRenderBackend;
    library_path: string | null;
    default_dpi: number;
    default_format: PdfImageFormat;
    grayscale: boolean;
}

/** Whether PDF import can run, and why not if it cannot. */
export interface PdfAvailability {
    available: boolean;
    /** Which renderer answered. */
    backend: PdfRenderBackend;
    /**
     * Whether this backend can take a PDF's own text layer. Gate the text-layer
     * features on this rather than on the backend name, so the frontend never
     * has to know which renderers can do what.
     */
    can_extract_text: boolean;
    /**
     * Platform filename of the shared library, e.g. `libpdfium.so`. `null` for
     * a renderer with no library -- Hayro is compiled into the server.
     */
    library: string | null;
    /** The pdfium-binaries release the backend's bindings are pinned to. */
    pinned_release: string | null;
    error?: string;
}

export interface PdfSource {
    name: string;
    size_bytes: number;
    page_count: number;
}

/**
 * What kind of text a page carries.
 *
 * `born` is the typesetter's own text and is exact. `ocr_invisible` is somebody
 * else's OCR painted over a scan in an invisible render mode -- selectable but
 * not drawn -- so its quality is unknown and usually worse than a fresh
 * recognition pass. We report the difference rather than quietly treating them
 * as the same thing.
 */
export type TextLayerKind = 'none' | 'born' | 'ocr_invisible' | 'mixed';

export interface PdfProbePage {
    index: number;
    width_points: number;
    height_points: number;
    width_px: number;
    height_px: number;
    has_text: boolean;
    text_layer: TextLayerKind;
}

export interface PdfProbe {
    name: string;
    page_count: number;
    has_text_layer: boolean;
    text_layer: TextLayerKind;
    pages: PdfProbePage[];
    dpi: number;
    /** Prefill for the "first page filename" field. */
    suggested_first_filename: string;
}

export interface PdfTextResponse {
    page: number;
    text: string;
    has_text: boolean;
}

/** Result of asking what an import would be named, without importing. */
export interface PdfNamePreview {
    count: number;
    first?: string;
    last?: string;
    conflicts: string[];
    error?: string;
}

export interface PdfImportPageResult {
    pdf_page: number;
    scan: string;
    success: boolean;
    error?: string;
}

export interface PdfImportJobStatus {
    source: string;
    total_pages: number;
    processed_pages: number;
    status: 'Running' | 'Completed' | 'Failed' | 'Cancelled';
    results: PdfImportPageResult[];
    error: string | null;
}

export const PDF_DPI_MIN = 36;
export const PDF_DPI_MAX = 1200;
