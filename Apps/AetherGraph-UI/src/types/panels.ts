export type PanelId =
    | 'page-list'
    | 'section-structure'
    | 'work-items'

    | 'page-strips'
    | 'page-canvas'

    | 'tools'
    | 'ocr-structure'
    | 'structural-tree'
    ;

export type PanelVisibility = Record<PanelId, boolean>;
