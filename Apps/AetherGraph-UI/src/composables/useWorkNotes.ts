import {
    computed,
    inject,
    provide,
    ref,
    watch,
    type ComputedRef,
    type InjectionKey,
    type Ref,
} from 'vue';
import type { Audience, NewWorkItem, WorkItem, WorkItemPatch, WorkNotes, WorkStatus } from '../types/worknotes';
import { openCount, openCountFor } from '../utils/workItems';

/**
 * A project's work items, loaded once and kept in step.
 *
 * Provided from `App.vue` rather than owned by the Work page, for two reasons:
 * the nav bar shows how many items are open from anywhere in the project, and
 * the WorkItems side panel will want the same list without fetching it a second
 * time.
 *
 * There is no timer. The list is refetched when the project changes, after
 * anything this composable writes, and when an agent moves -- which is the one
 * case where items appear without the user doing anything. A Refresh button
 * covers the rest; a book's queue is not live data.
 */
export interface WorkNotesContext {
    items: Ref<WorkItem[]>;
    loading: Ref<boolean>;
    /** Last failure, for the page to show. Cleared by the next success. */
    error: Ref<string | null>;
    openCount: ComputedRef<number>;
    openForHuman: ComputedRef<number>;
    refresh: () => Promise<void>;
    create: (item: NewWorkItem) => Promise<WorkItem | null>;
    update: (id: string, patch: WorkItemPatch) => Promise<WorkItem | null>;
    setStatus: (id: string, status: WorkStatus) => Promise<WorkItem | null>;
    setAudience: (id: string, audience: Audience) => Promise<WorkItem | null>;
    reply: (id: string, text: string) => Promise<WorkItem | null>;
    remove: (id: string) => Promise<boolean>;
}

const workNotesKey: InjectionKey<WorkNotesContext> = Symbol('workNotes');

/**
 * @param machineName the project to follow.
 * @param agentSeq the agent-focus sequence number, when there is one. It is
 *   passed in rather than injected because this is provided from the same
 *   component as the focus context, and a component cannot inject what it
 *   provides.
 */
export function provideWorkNotesContext(
    machineName: Ref<string>,
    agentSeq?: ComputedRef<number | undefined>,
) {
    const items = ref<WorkItem[]>([]);
    const loading = ref(false);
    const error = ref<string | null>(null);

    const base = () => `/api/projects/${machineName.value}/worknotes`;

    async function refresh(): Promise<void> {
        if (!machineName.value) {
            items.value = [];
            return;
        }
        loading.value = true;
        try {
            const res = await fetch(base());
            if (!res.ok) {
                // A project that has never been opened has no file, and the
                // server says so with an empty database, not a 404 -- so a
                // failure here is a real one and worth showing.
                throw new Error(await res.text() || `HTTP ${res.status}`);
            }
            const db = (await res.json()) as WorkNotes;
            items.value = db.items ?? [];
            error.value = null;
        } catch (e) {
            items.value = [];
            error.value = e instanceof Error ? e.message : String(e);
        } finally {
            loading.value = false;
        }
    }

    /**
     * Send one write and fold the answer back into the list.
     *
     * The server returns the item as it now stands, so the list is updated from
     * that rather than from what we hoped would happen. Nothing is written
     * optimistically: an item the user ticks that then fails to save would be
     * worse than a tick that takes a moment.
     */
    async function send(
        url: string,
        method: string,
        body?: unknown,
    ): Promise<WorkItem | null> {
        try {
            const res = await fetch(url, {
                method,
                headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
                body: body === undefined ? undefined : JSON.stringify(body),
            });
            if (!res.ok) {
                throw new Error(await res.text() || `HTTP ${res.status}`);
            }
            const item = (await res.json()) as WorkItem;
            error.value = null;

            const index = items.value.findIndex((candidate) => candidate.id === item.id);
            if (index === -1) {
                items.value = [...items.value, item];
            } else {
                items.value = items.value.map((candidate) =>
                    candidate.id === item.id ? item : candidate,
                );
            }
            return item;
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
            return null;
        }
    }

    const create = (item: NewWorkItem) => send(base(), 'POST', item);

    const update = (id: string, patch: WorkItemPatch) =>
        send(`${base()}/${id}`, 'PATCH', patch);

    const setStatus = (id: string, status: WorkStatus) => update(id, { status });

    const setAudience = (id: string, audience: Audience) => update(id, { audience });

    const reply = (id: string, text: string) =>
        send(`${base()}/${id}/replies`, 'POST', { text });

    async function remove(id: string): Promise<boolean> {
        try {
            const res = await fetch(`${base()}/${id}`, { method: 'DELETE' });
            if (!res.ok) {
                throw new Error(await res.text() || `HTTP ${res.status}`);
            }
            items.value = items.value.filter((item) => item.id !== id);
            error.value = null;
            return true;
        } catch (e) {
            error.value = e instanceof Error ? e.message : String(e);
            return false;
        }
    }

    watch(machineName, () => void refresh(), { immediate: true });

    // An agent filing items while the user watches is the one case where the
    // queue changes without them touching anything, and `seq` is bumped on
    // every move an agent makes.
    if (agentSeq) {
        watch(agentSeq, (seq) => {
            if (seq !== undefined) void refresh();
        });
    }

    const context: WorkNotesContext = {
        items,
        loading,
        error,
        openCount: computed(() => openCount(items.value)),
        openForHuman: computed(() => openCountFor(items.value, 'human')),
        refresh,
        create,
        update,
        setStatus,
        setAudience,
        reply,
        remove,
    };

    provide(workNotesKey, context);
    return context;
}

export function useWorkNotesContext() {
    const context = inject(workNotesKey);
    if (!context) {
        throw new Error('Work notes context was not provided');
    }
    return context;
}
