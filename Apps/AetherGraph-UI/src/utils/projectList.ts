/**
 * Filtering and ordering for the start screen's project list.
 *
 * Pure functions, kept out of the component so they can be tested without a
 * DOM -- the same arrangement as `workItems.ts`. The server already sorts by
 * name; these are what the user reaches for once the list is long enough that
 * a single order is not enough.
 */

import type { ProjectListEntry } from '../types/project';

/** How the list can be ordered. */
export type ProjectSort = 'name' | 'pages' | 'work';

export interface ProjectSortOption {
    sort: ProjectSort;
    /** What it is called in the interface. */
    label: string;
}

/** The orders on offer, in the order they should be offered. */
export const PROJECT_SORTS: ProjectSortOption[] = [
    { sort: 'name', label: 'Name' },
    { sort: 'pages', label: 'Most pages' },
    { sort: 'work', label: 'Most work to do' },
];

/**
 * Keep the projects whose name or machine name contains the needle.
 *
 * Both, because the two are often different enough that the user remembers
 * only one of them -- a book filed as `grimms-1857` may be titled "Kinder- und
 * Hausmärchen". Blank needle keeps everything.
 */
export function filterProjects(
    projects: ProjectListEntry[],
    needle: string,
): ProjectListEntry[] {
    const term = needle.trim().toLowerCase();
    if (!term) return projects;

    return projects.filter((project) =>
        `${project.name}\n${project.machine_name}`.toLowerCase().includes(term),
    );
}

/** Name order, case-folded, machine name breaking a tie. Mirrors the server's. */
function byName(a: ProjectListEntry, b: ProjectListEntry): number {
    const byTitle = a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
    return byTitle !== 0 ? byTitle : a.machine_name.localeCompare(b.machine_name);
}

/**
 * An unknown count sorts as if it were zero.
 *
 * It is not zero -- see `ProjectListEntry.page_count` -- but a damaged file
 * should not win "most pages", and the row says plainly that the number is
 * unknown.
 */
function count(value: number | null): number {
    return value ?? 0;
}

/**
 * Order the list, without touching the array given.
 *
 * Every order falls back to name, so two books with the same page count do not
 * swap places between renders.
 */
export function sortProjects(
    projects: ProjectListEntry[],
    sort: ProjectSort,
): ProjectListEntry[] {
    const sorted = [...projects];

    switch (sort) {
        case 'pages':
            sorted.sort(
                (a, b) => count(b.page_count) - count(a.page_count) || byName(a, b),
            );
            break;
        case 'work':
            sorted.sort(
                (a, b) =>
                    count(b.open_work_items) - count(a.open_work_items) || byName(a, b),
            );
            break;
        default:
            sorted.sort(byName);
    }

    return sorted;
}

/** Filter and order in one call, the way the list page wants it. */
export function arrangeProjects(
    projects: ProjectListEntry[],
    needle: string,
    sort: ProjectSort,
): ProjectListEntry[] {
    return sortProjects(filterProjects(projects, needle), sort);
}
