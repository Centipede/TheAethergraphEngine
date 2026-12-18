<template>
  <article
      :id="item.id"
      class="work-item"
      :class="[`kind-${item.kind}`, { done: item.status === 'done' }]"
  >
    <header class="head">
      <sl-tooltip :content="meta.label">
        <sl-icon :name="meta.icon" class="kind-icon" :label="meta.label"></sl-icon>
      </sl-tooltip>

      <div class="head-main">
        <div class="title-row">
          <input
              v-if="editing"
              v-model="draftTitle"
              class="title-input"
              type="text"
              aria-label="Title"
          >
          <h4 v-else class="title">{{ item.title }}</h4>
        </div>

        <div class="chips">
          <code class="chip id" :title="`Work item ${item.id}`">{{ item.id }}</code>

          <span class="chip kind">{{ meta.label }}</span>

          <RouterLink v-if="pageLink" :to="pageLink" class="chip link">
            <sl-icon name="file-earmark-image"></sl-icon>
            {{ pageLabel }}
          </RouterLink>
          <span v-else-if="item.target.scope === 'page'" class="chip gone">
            {{ item.target.page }} — not in the book
          </span>
          <span v-else-if="item.target.scope === 'section'" class="chip">
            Section {{ item.target.section }}
          </span>
          <span v-else class="chip">Whole book</span>

          <span class="chip" :class="{ agent: item.author.by === 'agent' }">
            <sl-icon :name="item.author.by === 'agent' ? 'robot' : 'person'"></sl-icon>
            {{ item.author.label || (item.author.by === 'agent' ? 'AI' : 'Me') }}
          </span>

          <span class="chip audience">{{ audienceLabel }}</span>

          <span class="chip time" :title="item.created_at">{{ when }}</span>

          <span v-if="item.status === 'done'" class="chip done-chip">
            Done{{ item.closed_by === 'agent' ? ' by the AI' : '' }}
          </span>
        </div>
      </div>

      <label class="tick" :title="item.status === 'open' ? 'Mark as done' : 'Reopen'">
        <input
            type="checkbox"
            :checked="item.status === 'done'"
            :disabled="busy"
            @change="toggleDone"
        >
        <span class="tick-label">Done</span>
      </label>
    </header>

    <div class="body">
      <template v-if="editing">
        <textarea
            v-model="draftBody"
            class="body-input"
            rows="4"
            placeholder="What is wrong, what you tried, what should happen."
        ></textarea>
        <input
            v-model="draftExcerpt"
            class="title-input"
            type="text"
            placeholder="What the text says, for when the ids go stale"
            aria-label="Excerpt"
        >
      </template>

      <component
          :is="bodyComponent"
          v-else
          :item="item"
          :machine-name="machineName"
      />
    </div>

    <ul v-if="item.replies.length" class="replies">
      <li v-for="(reply, index) in item.replies" :key="index">
        <span class="reply-author" :class="{ agent: reply.by === 'agent' }">
          <sl-icon :name="reply.by === 'agent' ? 'robot' : 'person'"></sl-icon>
          {{ reply.label || (reply.by === 'agent' ? 'AI' : 'Me') }}
        </span>
        <span class="reply-text">{{ reply.text }}</span>
        <span class="reply-time" :title="reply.at">{{ formatWhen(reply.at) }}</span>
      </li>
    </ul>

    <footer class="actions">
      <template v-if="editing">
        <sl-button size="small" variant="primary" :loading="busy" @click="saveEdit">
          Save
        </sl-button>
        <sl-button size="small" @click="cancelEdit">Cancel</sl-button>
      </template>

      <template v-else-if="replying">
        <input
            ref="replyInputRef"
            v-model="draftReply"
            class="reply-input"
            type="text"
            :placeholder="replyPlaceholder"
            @keydown.enter.prevent="sendReply"
            @keydown.esc="replying = false"
        >
        <sl-button size="small" variant="primary" :loading="busy" @click="sendReply">
          Reply
        </sl-button>
        <sl-button size="small" @click="replying = false">Cancel</sl-button>
      </template>

      <template v-else>
        <sl-button size="small" variant="text" @click="startReply">
          <sl-icon slot="prefix" name="reply"></sl-icon>
          Reply
        </sl-button>

        <sl-button size="small" variant="text" @click="startEdit">
          <sl-icon slot="prefix" name="pencil"></sl-icon>
          Edit
        </sl-button>

        <sl-button size="small" variant="text" :loading="busy" @click="handOver">
          <sl-icon slot="prefix" name="arrow-left-right"></sl-icon>
          {{ item.audience === 'agent' ? 'Take it back' : 'Leave for the AI' }}
        </sl-button>

        <span class="spacer"></span>

        <sl-button
            v-if="!confirmingDelete"
            size="small"
            variant="text"
            @click="confirmingDelete = true"
        >
          <sl-icon slot="prefix" name="trash"></sl-icon>
          Delete
        </sl-button>
        <template v-else>
          <span class="delete-warning">Delete for good?</span>
          <sl-button size="small" variant="danger" :loading="busy" @click="confirmDelete">
            Delete
          </sl-button>
          <sl-button size="small" @click="confirmingDelete = false">Keep</sl-button>
        </template>
      </template>
    </footer>
  </article>
</template>

<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import { RouterLink, type RouteLocationRaw } from 'vue-router';
import type { WorkItem } from '../../types/worknotes';
import { useWorkNotesContext } from '../../composables/useWorkNotes';
import { useWorkPreviewContext } from '../../composables/useWorkPreviews';
import { AUDIENCE_LABELS, folioRouteFor, formatWhen, kindMeta } from '../../utils/workItems';
import NoteItem from './NoteItem.vue';
import MessageItem from './MessageItem.vue';
import RescanItem from './RescanItem.vue';
import FixHocrItem from './FixHocrItem.vue';
import InterpretWordItem from './InterpretWordItem.vue';

const props = defineProps<{ item: WorkItem; machineName: string }>();

const { update, setStatus, setAudience, reply, remove } = useWorkNotesContext();
const { printedName, pageOf } = useWorkPreviewContext();

const BODIES = {
  note: NoteItem,
  message: MessageItem,
  rescan: RescanItem,
  fix_hocr: FixHocrItem,
  interpret_word: InterpretWordItem,
} as const;

const meta = computed(() => kindMeta(props.item.kind));

// An unknown kind -- one written by a newer server than this build -- falls
// back to the plainest body rather than rendering nothing.
const bodyComponent = computed(() => BODIES[props.item.kind as keyof typeof BODIES] ?? NoteItem);

const when = computed(() => formatWhen(props.item.created_at));
const audienceLabel = computed(() => AUDIENCE_LABELS[props.item.audience]);

const pageLabel = computed(() => {
  const stem = props.item.target.page;
  if (!stem) return '';
  const name = printedName(stem);
  return name ? `Page ${name}` : stem;
});

/**
 * Where the item is worked. A rescan is settled in Recognise, where the OCR is
 * run; everything else is block and word work, which is Edit. A page the book
 * no longer holds gets no link at all.
 */
const pageLink = computed((): RouteLocationRaw | null => {
  const stem = props.item.target.page;
  if (!stem || !pageOf(stem)) return null;
  return {
    name: folioRouteFor(props.item.kind),
    params: { machineName: props.machineName, page: stem },
  };
});

const busy = ref(false);
const editing = ref(false);
const replying = ref(false);
const confirmingDelete = ref(false);
const replyInputRef = ref<HTMLInputElement | null>(null);

const draftTitle = ref('');
const draftBody = ref('');
const draftExcerpt = ref('');
const draftReply = ref('');

const replyPlaceholder = computed(() =>
    props.item.kind === 'interpret_word' ? 'What does it say?' : 'Say something about this',
);

async function run(action: () => Promise<unknown>): Promise<void> {
  busy.value = true;
  try {
    await action();
  } finally {
    busy.value = false;
  }
}

function toggleDone(): void {
  void run(() => setStatus(props.item.id, props.item.status === 'open' ? 'done' : 'open'));
}

function startEdit(): void {
  draftTitle.value = props.item.title;
  draftBody.value = props.item.body ?? '';
  draftExcerpt.value = props.item.excerpt ?? '';
  editing.value = true;
}

function cancelEdit(): void {
  editing.value = false;
}

async function saveEdit(): Promise<void> {
  await run(async () => {
    // Empty strings are how the server is told to clear these; the title is
    // sent only when it says something, since a blank one is refused.
    const saved = await update(props.item.id, {
      title: draftTitle.value.trim() || props.item.title,
      body: draftBody.value,
      excerpt: draftExcerpt.value,
    });
    if (saved) editing.value = false;
  });
}

async function startReply(): Promise<void> {
  replying.value = true;
  await nextTick();
  replyInputRef.value?.focus();
}

function sendReply(): void {
  const text = draftReply.value.trim();
  if (!text) return;
  void run(async () => {
    const saved = await reply(props.item.id, text);
    if (saved) {
      draftReply.value = '';
      replying.value = false;
    }
  });
}

function handOver(): void {
  void run(() => setAudience(props.item.id, props.item.audience === 'agent' ? 'human' : 'agent'));
}

function confirmDelete(): void {
  void run(async () => {
    await remove(props.item.id);
    confirmingDelete.value = false;
  });
}
</script>

<style scoped>
.work-item {
  /* Room above when a #wi-22 link scrolls this card into view. */
  scroll-margin: 1rem 0;
  padding: 0.875rem 1rem;
  background: var(--color-surface, #fff);
  border: 1px solid var(--color-border);
  border-left: 4px solid var(--color-accent);
  border-radius: 0.5rem;
}

.work-item.done {
  border-left-color: var(--color-border);
  opacity: 0.72;
}

.work-item.done .title {
  text-decoration: line-through;
}

.head {
  display: flex;
  align-items: flex-start;
  gap: 0.75rem;
}

.kind-icon {
  flex-shrink: 0;
  margin-top: 0.125rem;
  font-size: 20px;
  color: var(--color-text-muted);
}

.head-main {
  flex: 1;
  min-width: 0;
}

.title {
  margin: 0;
  font-size: 1rem;
  line-height: 1.3;
}

.chips {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.375rem;
  margin-top: 0.375rem;
}

.chip {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.0625rem 0.4375rem;
  font-size: 0.6875rem;
  text-transform: uppercase;
  letter-spacing: 0.02em;
  color: var(--color-text-muted);
  background: var(--color-bg-muted, #f1f3f5);
  border-radius: 999px;
  white-space: nowrap;
}

/*
 * The id is quoted back by the AI in prose ("I filed wi-22"), so it is printed
 * literally -- no uppercasing, no "#" -- and left selectable, because the way
 * it is used is to copy it into a reply.
 */
.chip.id {
  font-family: var(--mono);
  text-transform: none;
  letter-spacing: 0;
  user-select: text;
}

.chip.link {
  color: var(--color-accent);
  text-decoration: none;
}

.chip.link:hover {
  text-decoration: underline;
}

.chip.agent {
  color: var(--color-accent);
}

.chip.gone {
  color: #b45309;
}

.chip.done-chip {
  color: #15803d;
}

.tick {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.125rem;
  flex-shrink: 0;
  cursor: pointer;
  font-size: 0.625rem;
  text-transform: uppercase;
  color: var(--color-text-muted);
}

.tick input {
  width: 1.125rem;
  height: 1.125rem;
  cursor: pointer;
}

.body {
  margin-top: 0.625rem;
}

.title-input,
.body-input,
.reply-input {
  width: 100%;
  box-sizing: border-box;
  padding: 0.375rem 0.5rem;
  font: inherit;
  font-size: 0.875rem;
  color: var(--color-text);
  background: var(--color-surface);
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
}

.body-input {
  margin-bottom: 0.5rem;
  resize: vertical;
}

.replies {
  list-style: none;
  margin: 0.75rem 0 0;
  padding: 0;
  display: grid;
  gap: 0.375rem;
  border-top: 1px solid var(--color-border);
  padding-top: 0.5rem;
}

.replies li {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 0.5rem;
  font-size: 0.875rem;
}

.reply-author {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  font-size: 0.6875rem;
  text-transform: uppercase;
  color: var(--color-text-muted);
}

.reply-author.agent {
  color: var(--color-accent);
}

.reply-text {
  flex: 1;
  min-width: 10rem;
  white-space: pre-wrap;
}

.reply-time {
  font-size: 0.6875rem;
  color: var(--color-text-dimmed, var(--color-text-muted));
}

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.25rem;
  margin-top: 0.625rem;
}

.spacer {
  flex: 1;
}

.delete-warning {
  font-size: 0.8125rem;
  color: #b91c1c;
}
</style>
