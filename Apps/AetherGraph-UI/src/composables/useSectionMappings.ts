import { computed, ref } from 'vue';
import type { CompileReport, CompiledSection, MappingSummary } from '../types';

/**
 * Compile mode's reading session: which sections carry content, and what one of
 * them reads as.
 *
 * Reading is the whole shape of it. A mapping is derived — from the pages and
 * the section tree, by the server, on every write that could have moved it —
 * so there is nothing here to save and no optimistic update to make. What the
 * screen can do is ask again, which is why `load` is public and why every
 * answer replaces rather than merges.
 *
 * `compile` is the one thing that writes, and it writes derived files too: the
 * Markdown and its pictures, into the project. It is a POST for that reason,
 * and its answer is kept beside the reading rather than replacing it, so the
 * operator can go back to the prose and compile again.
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
    /** What the last compile wrote, until the operator moves to another section. */
    const report = ref<CompileReport | null>(null);
    const compiling = ref(false);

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
        // The report belongs to the section it was compiled from.
        report.value = null;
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

    /**
     * Compile the section on screen to Markdown, in the project.
     *
     * The file lands in `sections/compilations/<path_full>/`, pictures and all,
     * and the folder is rebuilt rather than added to. The answer carries the
     * Markdown itself, so the screen shows what was written without reading it
     * back.
     */
    async function compile(): Promise<void> {
        const pathFull = shownPath.value;
        if (!pathFull) return;

        compiling.value = true;
        error.value = null;
        try {
            const resp = await fetch(
                `/api/projects/${machineName()}/sections/compilations/${pathFull}`,
                { method: 'POST' },
            );
            if (!resp.ok) {
                error.value = await resp.text() || resp.statusText;
                return;
            }
            const written = (await resp.json()) as CompileReport;
            if (shownPath.value === pathFull) report.value = written;
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
        } finally {
            compiling.value = false;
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
        report,
        compiling,
        load,
        show,
        compile,
        reload,
    };
}
