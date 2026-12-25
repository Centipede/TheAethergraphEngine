<template>
  <div class="projects-layout">
    <aside class="logo-sidebar">
      <img src="/logos/aethergraph-logo.png" alt="AetherGraph Logo" class="main-logo" />
    </aside>

    <div class="projects-page">
      <h2>Projects</h2>

      <p v-if="errorMessage" class="error-message">
        {{ errorMessage }}
      </p>

      <p v-if="isLoading" class="muted">
        Loading projects…
      </p>

      <template v-else-if="projects.length > 0">
        <div v-if="projects.length > 1" class="list-controls">
          <sl-input
              class="filter-input"
              size="small"
              clearable
              placeholder="Filter by title"
              :value="filterText"
              @sl-input="filterText = ($event.target as HTMLInputElement).value"
              @sl-clear="filterText = ''"
          >
            <sl-icon slot="prefix" name="search"></sl-icon>
          </sl-input>

          <label class="sort-field">
            <span class="sort-label">Sort</span>
            <sl-select
                size="small"
                class="sort-select"
                :value="sort"
                @sl-change="sort = ($event.target as HTMLInputElement).value as ProjectSort"
            >
              <sl-option v-for="option in PROJECT_SORTS" :key="option.sort" :value="option.sort">
                {{ option.label }}
              </sl-option>
            </sl-select>
          </label>
        </div>

        <ul v-if="visibleProjects.length > 0" class="project-list">
          <li
              v-for="project in visibleProjects"
              :key="project.machine_name"
              class="project-list-item"
          >
            <div class="project-identity">
              <RouterLink
                  :to="`/projects/${project.machine_name}`"
                  class="project-link"
              >
                {{ project.name }}
              </RouterLink>

              <span class="project-machine-name">
                {{ project.machine_name }}
              </span>
            </div>

            <div class="project-counts">
              <span class="count-pages" :class="{ unknown: project.page_count === null }">
                {{ pagesLabel(project) }}
              </span>
              <span
                  v-if="project.open_work_items === null"
                  class="count-work unknown"
                  title="The work-item file could not be read"
              >work unknown</span>
              <span
                  v-else-if="project.open_work_items > 0"
                  class="count-work"
                  :title="`${project.open_work_items} work item(s) to do`"
              >{{ project.open_work_items }} to do</span>
            </div>
          </li>
        </ul>

        <p v-else class="muted no-match">
          No project matches “{{ filterText.trim() }}”.
        </p>
      </template>

      <p v-else class="muted">
        No projects yet.
      </p>

      <h3>New project</h3>

      <form class="form-grid" @submit.prevent="createProject">
        <label for="proj-name">Name</label>
        <input
            id="proj-name"
            v-model="newProject.name"
            type="text"
            name="name"
            placeholder="My Book"
            required
            @input="syncMachineNameFromName"
        >

        <label for="machine_name">
          Machine name
          <small>Letters, numbers, - and _ only</small>
        </label>
        <input
            id="machine_name"
            v-model="newProject.machine_name"
            type="text"
            name="machine_name"
            placeholder="my-book"
            pattern="[a-zA-Z0-9_\-]+"
            required
            @input="userEditedMachineName = true"
        >

        <div class="form-actions">
          <sl-button
              type="submit"
              variant="primary"
              :loading="isCreating"
              :disabled="isCreating"
          >
            Create
          </sl-button>
        </div>
      </form>

      <sl-details class="shared-brief" @sl-show="briefOpened = true">
        <span slot="summary">What the AI is told about every project — CLAUDE.md</span>
        <p class="brief-intro muted">
          <code>CLAUDE.md</code> sits beside the projects and is the first thing the agent
          reads. What belongs here is what holds for all of them — where to look for a
          project's own notes, the conventions of this machine. Anything about one book goes
          on that project's Agent page.
        </p>
        <NotesEditor
            v-if="briefOpened"
            url="/api/agent/notes"
            path="CLAUDE.md"
            :rows="14"
            hint="Nothing here yet. A line telling the agent to read
                  &lt;project&gt;/agent/NOTES.md first is a good start."
            template="# Working on the books here&#10;&#10;Check `&lt;project&gt;/agent/NOTES.md` before you start on a book.&#10;"
        />
      </sl-details>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import { useHead } from '@unhead/vue';
import type { Project, ProjectCreateForm, ProjectListEntry } from '../types/project';
import type { ProjectSort } from '../utils/projectList';
import { PROJECT_SORTS, arrangeProjects } from '../utils/projectList';
import NotesEditor from './agent/NotesEditor.vue';

useHead({
  title: 'Projects',
  /*
  // Example: Dynamically changing the favicon based on application state
  link: [
    {
      rel: 'icon',
      href: () => isLoading.value ? '/favicon-loading.svg' : '/favicon.svg'
    }
  ]
  */
});

const projects = ref<ProjectListEntry[]>([]);
const isLoading = ref(false);
const isCreating = ref(false);
const errorMessage = ref('');

// Filter and order live in the page, not the URL or storage: a shelf of books
// is read top to bottom, and the filter is a way of reaching one of them now,
// not a view the user would want restored a week later.
const filterText = ref('');
const sort = ref<ProjectSort>('name');

const visibleProjects = computed(() =>
    arrangeProjects(projects.value, filterText.value, sort.value),
);

const userEditedMachineName = ref(false);

// The shared brief is fetched when the panel is first opened, not with the page:
// most visits here are on the way into a project.
const briefOpened = ref(false);

const newProject = reactive<ProjectCreateForm>({
  name: '',
  machine_name: '',
});

/**
 * What the page says about a book's size.
 *
 * A null count means the page database would not parse -- saying "0 pages" for
 * a book that may hold four hundred would be worse than saying nothing.
 */
function pagesLabel(project: ProjectListEntry): string {
  if (project.page_count === null) return 'pages unknown';
  if (project.page_count === 0) return 'no pages yet';
  return project.page_count === 1 ? '1 page' : `${project.page_count} pages`;
}

function machineNameFromProjectName(name: string): string {
  return name
      .toLowerCase()
      .replace(/\s+/g, '-')
      .replace(/[^a-z0-9_-]/g, '');
}

function syncMachineNameFromName(): void {
  if (userEditedMachineName.value) {
    return;
  }

  newProject.machine_name = machineNameFromProjectName(newProject.name);
}

async function loadProjects(): Promise<void> {
  isLoading.value = true;
  errorMessage.value = '';

  try {
    const response = await fetch('/api/projects');

    if (!response.ok) {
      throw new Error(`Failed to load projects: ${response.status}`);
    }

    projects.value = await response.json() as ProjectListEntry[];
  } catch (error) {
    console.error(error);
    errorMessage.value = 'Could not load projects.';
  } finally {
    isLoading.value = false;
  }
}

async function createProject(): Promise<void> {
  isCreating.value = true;
  errorMessage.value = '';

  try {
    const response = await fetch('/api/projects', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(newProject),
    });

    if (!response.ok) {
      throw new Error(`Failed to create project: ${response.status}`);
    }

    // Creation answers with the project's metadata, not a list entry. Both
    // counts are nought by construction -- a project is made with no pages and
    // no work items -- so the row is built here rather than refetching.
    const createdProject = await response.json() as Project;

    projects.value.push({
      name: createdProject.name,
      machine_name: createdProject.machine_name,
      abbrev: createdProject.abbrev,
      description: createdProject.description,
      page_count: 0,
      open_work_items: 0,
    });

    newProject.name = '';
    newProject.machine_name = '';
    userEditedMachineName.value = false;
  } catch (error) {
    console.error(error);
    errorMessage.value = 'Could not create project.';
  } finally {
    isCreating.value = false;
  }
}

onMounted(() => {
  void loadProjects();
});
</script>

<style scoped>
.shared-brief {
  margin-top: 2rem;
}

.brief-intro {
  margin: 0 0 0.75rem;
  font-size: 0.875rem;
  max-width: 44rem;
  line-height: 1.5;
}

/* The page scrolls itself: the app shell is `overflow: hidden` at a fixed
   height, so with more than a screenful of books neither the last of them nor
   the create form below them could be reached. */
.projects-layout {
  position: relative;
  box-sizing: border-box;
  width: 100%;
  max-width: 80rem;
  margin: 0 auto;
  padding: 2rem 1rem;

  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
}

.logo-sidebar {
  position: absolute;
  top: 2rem;
  left: 1rem;
  width: 12rem;
  padding-top: 1rem;
}

.main-logo {
  width: 100%;
  height: auto;
  opacity: 0.9;
}

.projects-page {
  box-sizing: border-box;
  width: min(100%, 48rem);
  margin: 0 auto;
  padding: 0;
}

@media (max-width: 900px) {
  .projects-layout {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2rem;
  }

  .logo-sidebar {
    position: static;
    width: 8rem;
    padding-top: 0;
  }

  .projects-page {
    width: 100%;
  }
}

.list-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 1rem;
  margin-top: 1rem;
}

.filter-input {
  flex: 1 1 14rem;
}

.sort-field {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.sort-label {
  font-size: 0.8rem;
  color: var(--color-text-muted);
}

.sort-select {
  width: 11rem;
}

.no-match {
  margin: 1rem 0 2rem;
}

.project-list {
  list-style: none;
  padding: 0;
  margin: 1rem 0 2rem;
}

.project-list-item {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 0.5rem 1rem;
  padding: 0.75rem 0;
  border-bottom: 1px solid var(--color-border);
}

.project-identity {
  min-width: 0;
}

.project-link {
  font-weight: 600;
  color: var(--color-accent);
  text-decoration: none;
}

.project-link:hover {
  color: var(--color-accent-hover);
  text-decoration: underline;
}

.project-machine-name {
  margin-left: 0.5rem;
  font-size: 0.8rem;
  color: var(--color-text-muted);
}

.project-counts {
  display: flex;
  align-items: baseline;
  gap: 0.75rem;
  white-space: nowrap;
}

.count-pages {
  font-size: 0.8rem;
  color: var(--color-text-muted);
}

/* A count the server could not work out, rather than a count of nothing. */
.count-pages.unknown,
.count-work.unknown {
  font-style: italic;
}

.count-work {
  padding: 0 0.5rem;
  border-radius: 999px;
  background: var(--color-accent, #0d6efd);
  color: #fff;
  font-size: 0.7rem;
  font-weight: 700;
  line-height: 1.4rem;
}

.count-work.unknown {
  background: none;
  color: var(--color-text-muted);
  font-weight: 400;
  font-size: 0.8rem;
  padding: 0;
}

.muted {
  color: var(--color-text-muted);
}

.error-message {
  color: #dc2626;
}

.form-grid {
  display: grid;
  gap: 0.75rem;
}

.form-grid label {
  display: grid;
  gap: 0.25rem;
  font-weight: 600;
}

.form-grid small {
  font-weight: 400;
  color: var(--color-text-muted);
}

.form-grid input {
  padding: 0.5rem 0.625rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font: inherit;
}

.form-actions {
  margin-top: 0.5rem;
}
</style>
