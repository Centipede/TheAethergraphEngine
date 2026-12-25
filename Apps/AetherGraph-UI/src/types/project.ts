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
    /**
     * Marks the one flow a parent organised into flows is given as its
     * `subsection_default_flow`: the default flow, which holds whatever does not
     * specifically belong to another flow and leaves no segment in the coded path or
     * the breadcrumb. The UI calls it the *default container*, since the marking says
     * nothing about what sort of content the flow carries; in code it is the default
     * flow. The marking is what counts and not the name. A book is free to mark none -- which only means the Codex cannot assign a default for
     * the operator and has to say so.
     */
    is_default?: boolean;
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

/**
 * A project as the start screen lists it.
 *
 * `GET /api/projects` serves these rather than whole projects: the list needs
 * the identity and the two counts, not the palette and the flow schemas.
 */
export interface ProjectListEntry {
    name: string;
    machine_name: string;
    abbrev: string | null;
    description: string | null;
    /** Pages ingested. Null when the page database will not parse. */
    page_count: number | null;
    /** Work items still open. Null when the work-item file will not parse. */
    open_work_items: number | null;
}

export interface ProjectCreateForm {
    name: string;
    machine_name: string;
}
