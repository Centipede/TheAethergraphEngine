import { computed, ref } from 'vue';
import type { CompiledSection, MappingSummary } from '../types';

/**
 * Compile mode's reading session: which sections carry content, and what one of
 * them reads as.
 *
 * Read-only, which is the whole shape of it. A mapping is derived — from the
 * pages and the section tree, by the server, on every write that could have
 * moved it — so there is nothing here to save and no optimistic update to make.
 * What the screen can do is ask again, which is why `load` is public and why
 * every answer replaces rather than merges.
 */
export function useSectionMappings(machineName: () => string) {
    const summaries = ref<MappingSummary[]>([]);
    const section = ref<CompiledSection | null>(null);
    /** The section being shown, even while it is still loading or has none. */
    const shownPath = ref<string | null>(null);
    const loading = ref(false);
    const error = ref<string | null>(null);
    /**
     * Whether the shown section has no mapping at all.
     *
     * Not an error. It is the state of every section until a sweep has derived
     * one, and of any section that holds no blocks — an empty parent above its
     * chapters, a flow nothing is filed under — so the screen says which of
     * those it is in words rather than showing a failure.
     */
    const unmapped = ref(false);

    /** The mappings by path, for the tree to mark its rows from. */
    const byPath = computed(() => {
        const map = new Map<string, MappingSummary>();
        for (const summary of summaries.value) map.set(summary.path_full, summary);
        return map;
    });

    const blocks = computed(() => section.value?.blocks ?? []);

    /** Logical blocks across every mapping the book holds. */
    const totalBlocks = computed(
        () => summaries.value.reduce((sum, s) => sum + s.content_blocks, 0),
    );

    async function load(): Promise<void> {
        loading.value = true;
        error.value = null;
        try {
            const resp = await fetch(`/api/projects/${machineName()}/sections/mappings`);
            if (!resp.ok) {
                error.value = await resp.text() || resp.statusText;
                return;
            }
            summaries.value = (await resp.json()) as MappingSummary[];
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
        } finally {
            loading.value = false;
        }
    }

    /**
     * Read one section back as text.
     *
     * A 404 is the ordinary answer for a section with no mapping, so it sets
     * `unmapped` rather than `error`: the server cannot tell "nothing has
     * derived one yet" from "this section holds no content", and neither
     * reading is a fault.
     */
    async function show(pathFull: string | null): Promise<void> {
        shownPath.value = pathFull;
        section.value = null;
        unmapped.value = false;
        if (!pathFull) return;

        loading.value = true;
        error.value = null;
        try {
            const resp = await fetch(
                `/api/projects/${machineName()}/sections/mappings/${pathFull}`,
            );
            if (resp.status === 404) {
                unmapped.value = true;
                return;
            }
            if (!resp.ok) {
                error.value = await resp.text() || resp.statusText;
                return;
            }
            const compiled = (await resp.json()) as CompiledSection;
            // A slower answer for a section the operator has since clicked past
            // is thrown away rather than shown under the wrong heading.
            if (shownPath.value === pathFull) section.value = compiled;
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
        } finally {
            loading.value = false;
        }
    }

    /** Re-read both the list and whatever section is open. */
    async function reload(): Promise<void> {
        await load();
        if (shownPath.value) await show(shownPath.value);
    }

    return {
        summaries,
        byPath,
        section,
        blocks,
        shownPath,
        unmapped,
        totalBlocks,
        loading,
        error,
        load,
        show,
        reload,
    };
}
