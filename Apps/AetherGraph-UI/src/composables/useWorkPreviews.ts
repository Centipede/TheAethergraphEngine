import { inject, provide, ref, type InjectionKey, type Ref } from 'vue';
import type { HocrBbox, HocrLevel, HocrNode, HocrPage, Page } from '../types';
import { findItem } from '../types/hocr';
import { fetchHocrPage } from './useHocr';
import { stemOfScan } from '../utils/workItems';

/** What a work item's element id turned out to be, when it still resolves. */
export interface ElementBox {
    id: string;
    level: HocrLevel;
    bbox: HocrBbox;
    /** The words under it, joined -- what the scan says there now. */
    text: string;
}

/**
 * The page database and the hOCR a work item's crops need.
 *
 * Provided by the Work page and injected by the tiles, rather than drilled
 * through the card: a page's hOCR is fetched at most once however many items
 * point at it, which matters when an agent has filed a dozen on one page.
 *
 * Every lookup can answer "no". A work item's element ids go stale -- a merge,
 * a split or a rescan renumbers them -- and a page can be deleted outright. An
 * item that can no longer be resolved is shown with its excerpt instead; it is
 * never an error.
 */
export interface WorkPreviewContext {
    pages: Ref<Page[]>;
    loading: Ref<boolean>;
    /** The page a stem names, if the book still holds it. */
    pageOf: (stem: string) => Page | undefined;
    /** The printed page name, which is what to show a person. */
    printedName: (stem: string) => string | null;
    /** Where an element is on the scan, or null if that id is no longer there. */
    elementBox: (stem: string, id: string) => Promise<ElementBox | null>;
    reloadPages: () => Promise<void>;
}

const workPreviewKey: InjectionKey<WorkPreviewContext> = Symbol('workPreviews');

function textOf(node: HocrNode): string {
    if ('words' in node) {
        return node.words.map((word) => word.text).join(' ').trim();
    }
    if ('lines' in node) {
        return node.lines
            .map((line) => line.words.map((word) => word.text).join(' '))
            .join(' ')
            .trim();
    }
    if ('blocks' in node) {
        return node.blocks
            .flatMap((block) => block.lines)
            .map((line) => line.words.map((word) => word.text).join(' '))
            .join(' ')
            .trim();
    }
    return (node.text ?? '').trim();
}

export function provideWorkPreviewContext(machineName: Ref<string>) {
    const pages = ref<Page[]>([]);
    const loading = ref(false);

    // One in-flight promise per stem, kept so that several tiles asking at once
    // share the fetch rather than racing. Null means "asked, and there is no
    // hOCR" -- a page nobody has OCR'd yet, which is a perfectly ordinary
    // thing for a rescan item to be about.
    const hocrByStem = new Map<string, Promise<HocrPage | null>>();

    async function reloadPages(): Promise<void> {
        if (!machineName.value) {
            pages.value = [];
            return;
        }
        loading.value = true;
        try {
            const res = await fetch(`/api/projects/${machineName.value}/pages`);
            pages.value = res.ok ? ((await res.json()).pages ?? []) : [];
        } catch {
            pages.value = [];
        } finally {
            loading.value = false;
        }
        hocrByStem.clear();
    }

    const pageOf = (stem: string) => pages.value.find((page) => stemOfScan(page.scan) === stem);

    const printedName = (stem: string) => {
        const name = pageOf(stem)?.name?.trim();
        return name ? name : null;
    };

    async function hocrOf(stem: string): Promise<HocrPage | null> {
        let pending = hocrByStem.get(stem);
        if (!pending) {
            pending = fetchHocrPage(machineName.value, stem, { isNoHocrAcceptable: true }).catch(
                () => null,
            );
            hocrByStem.set(stem, pending);
        }
        return pending;
    }

    async function elementBox(stem: string, id: string): Promise<ElementBox | null> {
        const page = await hocrOf(stem);
        if (!page) return null;

        const node = findItem(page, id);
        if (!node) return null;

        return { id, level: node.level, bbox: node.bbox, text: textOf(node) };
    }

    const context: WorkPreviewContext = {
        pages,
        loading,
        pageOf,
        printedName,
        elementBox,
        reloadPages,
    };

    provide(workPreviewKey, context);
    return context;
}

export function useWorkPreviewContext() {
    const context = inject(workPreviewKey);
    if (!context) {
        throw new Error('Work preview context was not provided');
    }
    return context;
}
