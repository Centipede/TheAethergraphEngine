import type {EditorPalette} from "./hocr_interaction.ts";

export interface Author {
    full_name: string;
    abbrev: string | null;
}

export interface ColorSpecification {
    base_color?: string;
    hue_shift?: number;
    lightness_shift?: number;
    saturation_shift?: number;
}

export interface FlowSchema {
    name: string;
    /**
     * Prose account of which reading stream this flow is -- what its content is and how
     * it is set -- written by the user. It is what the MCP agent reads to decide which
     * flow a CAREA belongs to, so it is free text rather than a rule.
     */
    description?: string | null;
    color?: ColorSpecification;
}

export interface LayoutSchema {
    name: string;
    /**
     * Prose account of which area of the page this layout occupies, written by the
     * user. It is what the MCP agent reads to decide which layout a CAREA belongs to,
     * so it is free text rather than coordinates.
     */
    description?: string | null;
    color?: ColorSpecification;
}

export interface ProcessingSettings {
    desaturate: boolean;
    contrast: number;
    brightness: number;
}

export interface Project {
    name: string;
    machine_name: string;
    abbrev: string | null;
    description: string | null;
    authors: Author[];
    published: string | null;
    ocr_language: string | null;
    flows: FlowSchema[];
    layouts: LayoutSchema[];
    processing?: ProcessingSettings | null;
    editor_palette: EditorPalette;
}

export interface ProjectCreateForm {
    name: string;
    machine_name: string;
}
