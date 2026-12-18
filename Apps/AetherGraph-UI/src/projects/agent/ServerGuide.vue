<!-- src/projects/agent/ServerGuide.vue -->
<template>
  <section class="server-guide">
    <header class="guide-head">
      <div>
        <h3>What the server tells it</h3>
        <p class="muted summary">
          Beside what the AI works out for itself, the server hands every agent the same
          orientation and a set of guides it can ask for by name. This is that text, exactly as
          it is sent. You never have to quote any of it: the agent fetches a guide itself, with
          a tool, when it starts that kind of job.
        </p>
      </div>

      <sl-button size="small" :loading="loading" @click="load">
        <sl-icon slot="prefix" name="arrow-clockwise"></sl-icon>
        Reload
      </sl-button>
    </header>

    <p v-if="error" class="error-message">{{ error }}</p>

    <template v-if="guide">
      <article class="entry">
        <div class="entry-row">
          <button class="entry-name" @click="toggle('__instructions__')">
            <sl-icon :name="open === '__instructions__' ? 'chevron-down' : 'chevron-right'"></sl-icon>
            <strong>Instructions</strong>
          </button>
          <span class="muted entry-meta">
            sent at the start of every session · {{ guide.instructions_chars }} characters
          </span>
        </div>
        <div v-if="open === '__instructions__'" class="entry-body">
          <p class="muted note">
            This goes into the agent's prompt whether it asks for it or not, and some clients
            shorten it. That is why it stays this brief, and why the procedures below are kept
            out of it. Shown as sent, unrendered, because its length in characters is the thing
            that matters about it.
          </p>
          <pre class="guide-source">{{ guide.instructions }}</pre>
        </div>
      </article>

      <article v-for="topic in guide.topics" :key="topic.name" class="entry">
        <div class="entry-row">
          <button class="entry-name" @click="toggle(topic.name)">
            <sl-icon :name="open === topic.name ? 'chevron-down' : 'chevron-right'"></sl-icon>
            <code>{{ topic.name }}</code>
          </button>
          <span class="muted entry-meta">{{ topic.summary }}</span>
        </div>
        <div v-if="open === topic.name" class="entry-body">
          <!-- Sanitized in renderMarkdown, as every v-html in this app is. -->
          <article class="markdown" v-html="renderMarkdown(topic.body)"></article>
        </div>
      </article>
    </template>

    <p v-else-if="loading" class="muted">Loading…</p>
  </section>
</template>

<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { loadAgentGuide } from '../../composables/useAgentFiles';
import { renderMarkdown } from '../../utils/renderMarkdown';
import type { AgentGuide } from '../../types/agent';

/**
 * The server's own instructions and guide topics, read-only, one open at a time.
 *
 * Read-only because this text is compiled into the server: it is not the
 * agent's file to rewrite and not the user's either. It is here for one reason,
 * which is that nothing the server says to an agent should be invisible to the
 * person watching it work. A guide is a tool call, so a user who knows what is
 * in these topics can tell when an agent is working from them and when it is
 * improvising.
 *
 * Loaded on its own rather than with the project overview: it is the same text
 * for every book, and a failure to read it must not cost the page its notes.
 *
 * The topics are rendered, the instructions are not. A topic is documentation
 * and reads better as prose; the instructions are a payload with a budget, and
 * seeing them exactly as they go over the wire is the point of showing them.
 */
const guide = ref<AgentGuide | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);
const open = ref<string | null>(null);

function toggle(name: string): void {
  open.value = open.value === name ? null : name;
}

async function load(): Promise<void> {
  loading.value = true;
  try {
    guide.value = await loadAgentGuide();
    error.value = null;
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e);
  } finally {
    loading.value = false;
  }
}

onMounted(() => void load());
</script>

<style scoped>
.server-guide {
  display: grid;
  gap: 0.5rem;
}

.guide-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
}

.guide-head h3 {
  margin: 0;
}

.summary {
  margin: 0.25rem 0 0;
  font-size: 0.875rem;
  max-width: 44rem;
  line-height: 1.5;
}

.entry {
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  padding: 0.375rem 0.625rem;
}

.entry-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.entry-name {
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

.entry-meta {
  font-size: 0.8125rem;
}

.entry-body {
  padding-top: 0.5rem;
}

.note {
  margin: 0 0 0.5rem;
  font-size: 0.8125rem;
  max-width: 44rem;
  line-height: 1.5;
}

/* Wrapped, not scrolled sideways: this is prose, unlike the scripts in ToolsList. */
.guide-source {
  margin: 0;
  max-height: 28rem;
  overflow: auto;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.75rem;
  line-height: 1.5;
  white-space: pre-wrap;
  word-break: break-word;
}

.error-message {
  margin: 0;
  color: #dc2626;
}

.muted {
  color: var(--color-text-muted);
}
</style>
