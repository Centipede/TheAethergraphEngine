import { describe, expect, it } from 'vitest';
import type { ProjectListEntry } from '../types/project';
import { arrangeProjects, filterProjects, sortProjects } from './projectList';

function project(
    name: string,
    machine_name: string,
    page_count: number | null = 0,
    open_work_items: number | null = 0,
): ProjectListEntry {
    return { name, machine_name, abbrev: null, description: null, page_count, open_work_items };
}

const shelf: ProjectListEntry[] = [
    project('Kinder- und Hausmärchen', 'grimms-1857', 420, 3),
    project('aesops fables', 'aesop', 96, 0),
    project('Beowulf', 'beowulf', 420, 11),
];

const names = (projects: ProjectListEntry[]): string[] =>
    projects.map((p) => p.machine_name);

describe('filterProjects', () => {
    it('keeps everything when the needle is blank', () => {
        expect(filterProjects(shelf, '   ')).toHaveLength(3);
    });

    it('matches the title, ignoring case', () => {
        expect(names(filterProjects(shelf, 'BEOWULF'))).toEqual(['beowulf']);
    });

    it('matches the machine name as well as the title', () => {
        expect(names(filterProjects(shelf, 'grimms'))).toEqual(['grimms-1857']);
    });

    it('matches inside a word, not just at its start', () => {
        expect(names(filterProjects(shelf, 'märchen'))).toEqual(['grimms-1857']);
    });

    it('returns nothing when no project matches', () => {
        expect(filterProjects(shelf, 'odyssey')).toEqual([]);
    });
});

describe('sortProjects', () => {
    it('orders by name regardless of case', () => {
        expect(names(sortProjects(shelf, 'name'))).toEqual([
            'aesop',
            'beowulf',
            'grimms-1857',
        ]);
    });

    it('puts the biggest book first, breaking a tie by name', () => {
        expect(names(sortProjects(shelf, 'pages'))).toEqual([
            'beowulf',
            'grimms-1857',
            'aesop',
        ]);
    });

    it('puts the most outstanding work first', () => {
        expect(names(sortProjects(shelf, 'work'))).toEqual([
            'beowulf',
            'grimms-1857',
            'aesop',
        ]);
    });

    it('leaves the array it was given alone', () => {
        const before = names(shelf);
        sortProjects(shelf, 'pages');
        expect(names(shelf)).toEqual(before);
    });

    it('sorts an unknown count as if it were nothing', () => {
        const damaged = [project('Damaged', 'damaged', null, null), project('Small', 'small', 1, 1)];
        expect(names(sortProjects(damaged, 'pages'))).toEqual(['small', 'damaged']);
        expect(names(sortProjects(damaged, 'work'))).toEqual(['small', 'damaged']);
    });
});

describe('arrangeProjects', () => {
    it('filters first, then orders what is left', () => {
        const wide = [...shelf, project('Beowulf notes', 'beowulf-notes', 900, 0)];
        expect(names(arrangeProjects(wide, 'beowulf', 'pages'))).toEqual([
            'beowulf-notes',
            'beowulf',
        ]);
    });
});
