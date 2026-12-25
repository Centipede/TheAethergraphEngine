import { computed, ref } from 'vue';
import type { SectionRow, StructureProblem, StructureView, SubsectionType } from '../types';

/**
 * The Codex's session on a book's structure tree: the rows, the problems, and
 * the four operations that change them.
 *
 * Every operation is a request to the server and the answer is a fresh view, so
 * the tree is never mutated here. That is deliberate rather than lazy: adding a
 * flow level reparents a section's whole subtree, and the rule that it must
 * rewrite every `path_full` while moving no `path_coded` is one invariant with
 * one implementation. A second copy of it in TypeScript is exactly the drift
 * the server-side `structure_edit` exists to prevent -- the agent's `add_flows`
 * and this screen's button have to mean the same thing.
 *
 * It also means `path_coded` on screen is always the composed truth rather than
 * a guess, which matters because the operator reads codes off this table to
 * cite them.
 */
export function useStructureView(machineName: () => string) {
    const view = ref<StructureView | null>(null);
    const loading = ref(false);
    const error = ref<string | null>(null);
    /** The last operation's report, for the tools panel to show. */
    const lastReport = ref<{ changed: string[]; skipped: string[] } | null>(null);
    /**
     * Whether that report is a preview rather than a record.
     *
     * The two read identically -- a list of placements -- and mean opposite
     * things, so the panel has to be able to say which it is showing. Cleared
     * by every request, so it cannot outlive the report it describes.
     */
    const lastWasPreview = ref(false);

    const rows = computed<SectionRow[]>(() => view.value?.rows ?? []);
    const problems = computed<StructureProblem[]>(() => view.value?.problems ?? []);
    const flowNames = computed<string[]>(() => view.value?.flow_names ?? []);
    const defaultFlowName = computed<string | null>(() => view.value?.default_flow_name ?? null);

    /** The problems on one section, by `path_full`. */
    const problemsFor = computed(() => {
        const map = new Map<string, StructureProblem[]>();
        for (const problem of problems.value) {
            const list = map.get(problem.path_full);
            if (list) list.push(problem);
            else map.set(problem.path_full, [problem]);
        }
        return map;
    });

    function absorb(data: StructureView) {
        view.value = data;
        lastReport.value = data.changed || data.skipped
            ? { changed: data.changed ?? [], skipped: data.skipped ?? [] }
            : null;
    }

    /**
     * Read the message out of a failed response.
     *
     * A refused edit answers with a `problems` array rather than prose, since
     * the operator needs to know which sections are at fault and not merely
     * that something was.
     */
    async function describeFailure(resp: Response): Promise<string> {
        const text = await resp.text();
        try {
            const json = JSON.parse(text);
            if (Array.isArray(json.problems) && json.problems.length) {
                return [json.error, ...json.problems.map(
                    (p: StructureProblem) => `${p.path_full} ${p.message}`,
                )].filter(Boolean).join('\n');
            }
            if (json.error) return json.error;
        } catch {
            // Not JSON — the body is the message.
        }
        return text || resp.statusText;
    }

    async function request(path: string, init?: RequestInit): Promise<boolean> {
        loading.value = true;
        error.value = null;
        lastWasPreview.value = false;
        try {
            const resp = await fetch(`/api/projects/${machineName()}${path}`, init);
            if (!resp.ok) {
                error.value = await describeFailure(resp);
                return false;
            }
            absorb((await resp.json()) as StructureView);
            return true;
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
            return false;
        } finally {
            loading.value = false;
        }
    }

    const post = (path: string, body: unknown) => request(path, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
    });

    /** Re-read the tree. Also how the screen recovers from a refused edit. */
    const load = () => request('/structure/view');

    /**
     * Write the same properties to every named section.
     *
     * The pane edits the table's whole pick, so this takes a list as the flows
     * operation does, and for the same reason: the tree is written once, and a
     * pick whose shared `path_id` would collide between siblings is refused
     * entire rather than applied to the rows that came first.
     *
     * `reassign` is what lets a value already on screen be replaced. The editor
     * sends it for a field the operator has deliberately typed into, and leaves
     * it off for a sweep: the same opt-in the agent's tools are held to, for the
     * same reason.
     */
    const changeSections = (body: {
        sections: string[];
        path_id?: string;
        number_code?: string;
        title?: string;
        pure_title?: string;
        title_prefix?: string;
        subsection_type?: SubsectionType;
        reassign?: boolean;
    }) => post('/structure/section', body);

    /**
     * Add parallel tracks to the named sections, or take them off.
     *
     * The whole selection in one call — all ten chapters at once — so the tree
     * is written once and cannot end up half reorganised.
     */
    const changeFlows = (body: {
        sections: string[];
        flow_names: string[];
        remove?: boolean;
        discard_contents?: boolean;
    }) => post('/structure/flows', body);

    /**
     * Turn picked headlines into sections, under a parent or at the root.
     *
     * Where the screen's two selections meet: the section picked in the table
     * says where, the headlines picked in the outline say what. A heading that
     * is already a section is skipped and reported rather than added twice,
     * since picking a range is a rough gesture.
     */
    const addSections = (body: {
        parent: string | null;
        headlines: { page: string; block_id: string }[];
    }) => post('/structure/sections', body);

    /**
     * File picked headlines under the sections they belong to.
     *
     * No parent comes from the screen: working out where each heading hangs is
     * the operation. The server has the page order and the headings' tracks, so
     * the rule -- a heading belongs to the last heading above it that stands at
     * a shallower level -- lives there beside the tree it reshapes, and the
     * batch is one request so that the whole book is nested or none of it is.
     *
     * `preview` reports the placement and writes nothing, answering with the
     * tree as it still stands: bulk nesting has no undo, so the operator reads
     * the list before the press that keeps it.
     */
    const organise = async (body: {
        headlines: { page: string; block_id: string }[];
        preview?: boolean;
    }) => {
        const ok = await post('/structure/organise', body);
        if (ok) lastWasPreview.value = body.preview === true;
        return ok;
    };

    /** Delete sections. `with_subsections` takes the subtree with them. */
    const deleteSections = (body: {
        sections: string[];
        with_subsections?: boolean;
    }) => request('/structure/sections', {
        method: 'DELETE',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
    });

    /** Sweep one level's codes from that level's style. */
    const numberLevel = (body: {
        level: string;
        under?: string;
        reassign?: boolean;
    }) => post('/structure/numbering', body);

    return {
        view,
        rows,
        problems,
        problemsFor,
        flowNames,
        defaultFlowName,
        loading,
        error,
        lastReport,
        lastWasPreview,
        load,
        changeSections,
        addSections,
        organise,
        deleteSections,
        changeFlows,
        numberLevel,
    };
}
