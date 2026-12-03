/** Rendered-image container format for PDF import. */
export type PdfImageFormat = 'png' | 'jpeg';

/** Where rasterising happens. `microservice` is reserved and not implemented. */
export type PdfRenderBackend = 'local' | 'microservice';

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
    /** Platform filename of the shared library, e.g. `libpdfium.so`. */
    library: string;
    /** The pdfium-binaries release the backend's bindings are pinned to. */
    pinned_release: string;
    error?: string;
}

export interface PdfSource {
    name: string;
    size_bytes: number;
    page_count: number;
}

export interface PdfProbePage {
    index: number;
    width_points: number;
    height_points: number;
    width_px: number;
    height_px: number;
    has_text: boolean;
}

export interface PdfProbe {
    name: string;
    page_count: number;
    has_text_layer: boolean;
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
