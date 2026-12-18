import { computed, ref, type Ref } from 'vue';
import type { AgentGuide, AgentOverview, NoteDoc, ToolDoc, ToolListing } from '../types/agent';

/**
 * Reading and writing the agent's Markdown files.
 *
 * No provide/inject and no shared cache: unlike the work items, nothing outside
 * these two pages needs the notes, and a count of them would mean nothing in the
 * nav bar. Each page loads what it shows.
 */

async function get<T>(url: string): Promise<T> {
    const res = await fetch(url);
    if (!res.ok) {
        throw new Error((await res.text()) || `HTTP ${res.status}`);
    }
    return (await res.json()) as T;
}

/** Notes and tools for one project, in one request. */
export const loadAgentOverview = (machineName: string) =>
    get<AgentOverview>(`/api/projects/${machineName}/agent`);

/** One script's text. */
export const loadAgentTool = (machineName: string, path: string) =>
    get<ToolDoc>(
        `/api/projects/${machineName}/agent/tools/${path
            .split('/')
            .map(encodeURIComponent)
            .join('/')}`,
    );

/**
 * What the server tells every agent: the instructions and every guide topic.
 *
 * Not per-project, and not a file the agent owns -- it is compiled into the
 * server. The page reads it so the person can see what an agent was told
 * without being asked to take our word for it.
 */
export const loadAgentGuide = () => get<AgentGuide>('/api/agent/guide');

/** `agent/tools/`, on its own, for a reload that leaves the editor alone. */
export const loadAgentTools = (machineName: string) =>
    get<ToolListing>(`/api/projects/${machineName}/agent/tools`);

/**
 * One Markdown file, with an editor's worth of state around it.
 *
 * The draft is kept apart from the file so a save that is refused loses
 * nothing: on a conflict the text the person typed stays in the textarea and
 * they choose what happens to it. `conflict` holds the server's own sentence --
 * it says which file moved and who probably moved it, and saying it again in
 * our own words here would only risk saying it differently.
 */
export function useAgentNote(url: Ref<string>) {
    const doc = ref<NoteDoc | null>(null);
    const draft = ref('');
    const loading = ref(false);
    const saving = ref(false);
    const error = ref<string | null>(null);
    const conflict = ref<string | null>(null);

    const dirty = computed(() => doc.value !== null && draft.value !== doc.value.text);

    /** Take the server's answer as the new truth, and the draft with it. */
    function adopt(next: NoteDoc): void {
        doc.value = next;
        draft.value = next.text;
        conflict.value = null;
        error.value = null;
    }

    async function load(): Promise<void> {
        loading.value = true;
        try {
            adopt(await get<NoteDoc>(url.value));
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
        } finally {
            loading.value = false;
        }
    }

    /**
     * Save the draft.
     *
     * @param force overwrite whatever is on disk now, after reading it to get a
     *   base the server will accept. Only reached from the conflict notice,
     *   where the person has been told the file moved and has said to go ahead.
     */
    async function save(force = false): Promise<boolean> {
        if (!doc.value) return false;
        saving.value = true;
        try {
            let base = doc.value;
            if (force) {
                base = await get<NoteDoc>(url.value);
            }

            const res = await fetch(url.value, {
                method: 'PUT',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({
                    text: draft.value,
                    base_modified: base.modified,
                    base_bytes: base.exists ? base.bytes : null,
                }),
            });

            if (res.status === 409) {
                conflict.value = (await res.text()) || 'The file has changed since it was opened.';
                return false;
            }
            if (!res.ok) {
                throw new Error((await res.text()) || `HTTP ${res.status}`);
            }

            adopt((await res.json()) as NoteDoc);
            return true;
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
            return false;
        } finally {
            saving.value = false;
        }
    }

    /** Throw the draft away and go back to the file as last read. */
    function revert(): void {
        if (doc.value) draft.value = doc.value.text;
        conflict.value = null;
    }

    return { doc, draft, dirty, loading, saving, error, conflict, load, save, revert, adopt };
}
