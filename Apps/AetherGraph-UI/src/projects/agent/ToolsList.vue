<!-- src/projects/agent/ToolsList.vue -->
<template>
  <section class="tools">
    <header class="tools-head">
      <div>
        <h3>Tools</h3>
        <p class="muted summary">
          <template v-if="listing.files.length">
            {{ listing.files.length }} file<template v-if="listing.files.length !== 1">s</template>
            in <code>{{ folder }}</code
            ><template v-if="listing.truncated">, and more that are not listed</template>.
          </template>
          <template v-else-if="listing.exists">
            <code>{{ folder }}</code> is there but empty.
          </template>
          <template v-else>
            No <code>{{ folder }}</code> yet. Scripts the AI writes and wants to keep for next
            time go there; it creates the folder itself.
          </template>
        </p>
      </div>

      <sl-button v-if="listing.exists" size="small" @click="emit('reload')">
        <sl-icon slot="prefix" name="arrow-clockwise"></sl-icon>
        Reload
      </sl-button>
    </header>

    <ul v-if="listing.files.length" class="tool-list">
      <li v-for="file in listing.files" :key="file.path" class="tool">
        <div class="tool-row">
          <button
              class="tool-name"
              :class="{ plain: !file.readable }"
              :disabled="!file.readable"
              :title="file.readable ? 'Show this file' : 'Too large to show here'"
              @click="toggle(file.path)"
          >
            <sl-icon :name="open === file.path ? 'chevron-down' : 'chevron-right'"></sl-icon>
            <code>{{ file.path }}</code>
          </button>
          <span class="muted tool-meta">
            {{ formatBytes(file.bytes) }}
            <template v-if="file.modified"> · {{ formatWhen(file.modified) }}</template>
          </span>
        </div>

        <div v-if="open === file.path" class="tool-body">
          <p v-if="loading" class="muted">Loading…</p>
          <p v-else-if="viewError" class="error-message">{{ viewError }}</p>
          <pre v-else-if="viewed" class="tool-source">{{ viewed.text }}</pre>
        </div>
      </li>
    </ul>
  </section>
</template>

<script setup lang="ts">
import { ref, watch } from 'vue';
import { loadAgentTool } from '../../composables/useAgentFiles';
import { formatWhen } from '../../utils/workItems';
import type { ToolDoc, ToolListing } from '../../types/agent';

/**
 * What the agent keeps in `agent/tools/`: read-only, one file open at a time.
 *
 * Read-only on purpose. These are the AI's own scripts, written for its own
 * use; the person wants to see what it has been running, and editing someone
 * else's Python in a textarea is not the way to change it. Deleting them is a
 * file-manager job.
 */
const props = defineProps<{
  machineName: string;
  folder: string;
  listing: ToolListing;
}>();

const emit = defineEmits<{ (e: 'reload'): void }>();

const open = ref<string | null>(null);
const viewed = ref<ToolDoc | null>(null);
const loading = ref(false);
const viewError = ref<string | null>(null);

async function toggle(path: string): Promise<void> {
  if (open.value === path) {
    open.value = null;
    return;
  }

  open.value = path;
  viewed.value = null;
  viewError.value = null;
  loading.value = true;
  try {
    viewed.value = await loadAgentTool(props.machineName, path);
  } catch (e) {
    viewError.value = e instanceof Error ? e.message : String(e);
  } finally {
    loading.value = false;
  }
}

// A reloaded listing may no longer hold what is open, and another project
// certainly does not.
watch(
    () => [props.machineName, props.listing] as const,
    () => {
      if (open.value && !props.listing.files.some((file) => file.path === open.value)) {
        open.value = null;
        viewed.value = null;
      }
    },
);

/** Sizes as a person reads them; kB in the decimal sense, as `ls -h` shows. */
function formatBytes(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1000 * 1000) return `${(bytes / 1000).toFixed(1)} kB`;
  return `${(bytes / (1000 * 1000)).toFixed(1)} MB`;
}
</script>

<style scoped>
.tools {
  display: grid;
  gap: 0.5rem;
}

.tools-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
}

.tools-head h3 {
  margin: 0;
}

.summary {
  margin: 0.25rem 0 0;
  font-size: 0.875rem;
  max-width: 44rem;
  line-height: 1.5;
}

.tool-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 0.25rem;
}

.tool {
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  padding: 0.375rem 0.625rem;
}

.tool-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.tool-name {
  display: flex;
  align-items: center;
  gap: 0.375rem;
  border: 0;
  padding: 0;
  background: none;
  color: inherit;
  font: inherit;
  cursor: pointer;
  text-align: left;
}

.tool-name.plain {
  cursor: default;
  opacity: 0.7;
}

.tool-meta {
  font-size: 0.75rem;
}

.tool-body {
  margin-top: 0.5rem;
  border-top: 1px solid var(--color-border);
  padding-top: 0.5rem;
}

.tool-source {
  margin: 0;
  max-height: 24rem;
  overflow: auto;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.75rem;
  line-height: 1.5;
  white-space: pre;
}

.error-message {
  margin: 0;
  color: #dc2626;
}

.muted {
  color: var(--color-text-muted);
}
</style>
