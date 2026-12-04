import type { PdfSettings } from './pdf';

/**
 * Where recognition runs. Exclusive: the local binary and the microservice
 * never stand in for one another. Docker and any other arrangement is set up
 * on the microservice, not here.
 */
export type OcrBackend = 'local' | 'microservice';

export type OcrServerStatus = 'unconfigured' | 'online' | 'offline';

export interface OcrServer {
    host: string;
    port: number;
}

/**
 * How to invoke a locally installed Tesseract. The argument shape is fixed;
 * only the binary and an optional parameter file are the user's to choose.
 */
export interface OcrLocalSettings {
    /** Blank means `tesseract`, resolved on PATH. */
    command: string | null;
    /** Blank means AetherGraph writes the hOCR config itself. */
    config_path: string | null;
}

/** What probing the local binary found. */
export interface OcrLocalAvailability {
    available: boolean;
    command: string;
    version?: string;
    tessdata_dir?: string;
    languages: string[];
    error?: string;
}

export interface OcrSettingsUpdate {
    server_1: OcrServer | null;
    server_2: OcrServer | null;
    backend: OcrBackend;
    local: OcrLocalSettings;
}

export interface ServiceStatus {
    server_1: OcrServerStatus;
    server_2: OcrServerStatus;
}

export interface SettingsStatus {
    openai_api_key_set: boolean;
    perplexity_api_key_set: boolean;
    ocr_server_1: OcrServer | null;
    ocr_server_2: OcrServer | null;
    ocr_backend: OcrBackend;
    ocr_local: OcrLocalSettings;
    ocr_server_1_status: OcrServerStatus;
    ocr_server_2_status: OcrServerStatus;
    pdf: PdfSettings;
}
