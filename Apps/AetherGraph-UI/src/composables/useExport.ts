import { computed, ref } from 'vue';
import type { ExportMode, ExportReport, SpineRow } from '../types';

/**
 * The Bindery's session: where the book stands, and what the last export of it
 * wrote.
 *
 * Two reads and one write, and the read is the interesting one. The spine says
 * which sections have been compiled, which carry content nobody has compiled
 * yet, and which were compiled before their pages last moved — so the operator
 * can see whether the book is ready to export before pressing anything.
 *
 * The write keeps its report beside the spine rather than replacing it: after
 * an export the screen should still show the book, with the report of what came
 * out of it. Both buttons share one report, since a second export supersedes
 * the first as the thing most recently written.
 */
export function useExport(machineName: () => string) {
    const spine = ref<SpineRow[]>([]);
    const loading = ref(false);
    const error = ref<string | null>(null);
    /** What the last export wrote, until the next one or a reload. */
    const report = ref<ExportReport | null>(null);
    /** The mode currently being written, so only its button spins. */
    const exporting = ref<ExportMode | null>(null);

    const compiled = computed(() => spine.value.filter(row => row.compiled).length);
    /** Sections that carry content nobody has compiled yet. */
    const missing = computed(() => spine.value.filter(row => row.mapped && !row.compiled));
    const stale = computed(() => spine.value.filter(row => row.stale));
    /** Whether there is anything at all to export. */
    const ready = computed(() => spine.value.some(row => row.compiled));

    async function load(): Promise<void> {
        loading.value = true;
        error.value = null;
        try {
            const resp = await fetch(`/api/projects/${machineName()}/exports`);
            if (!resp.ok) {
                error.value = await resp.text() || resp.statusText;
                return;
            }
            spine.value = (await resp.json()) as SpineRow[];
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
        } finally {
            loading.value = false;
        }
    }

    /**
     * Export the book, and re-read the spine afterwards.
     *
     * Re-read because an export is the moment the operator is looking hardest
     * at the state of the book: a compile run in another tab, or a structure
     * save since the screen was opened, should not be invisible in the row the
     * report is about.
     */
    async function write(mode: ExportMode): Promise<void> {
        exporting.value = mode;
        error.value = null;
        try {
            const resp = await fetch(`/api/projects/${machineName()}/exports/${mode}`, {
                method: 'POST',
            });
            if (!resp.ok) {
                error.value = await resp.text() || resp.statusText;
                return;
            }
            report.value = (await resp.json()) as ExportReport;
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
        } finally {
            exporting.value = null;
        }
        await load();
    }

    return {
        spine,
        loading,
        error,
        report,
        exporting,
        compiled,
        missing,
        stale,
        ready,
        load,
        write,
    };
}
