# Work Items

**Status December 13th 2026: implemented. The data model, the REST surface, the six MCP
tools, the project's Work page and the left-sidebar `WorkItems` panel are in. What is
left is section scope and the stale-id decision — see "Still to come".**

Work items are the AI↔human handover. MCP turned out to work best as a two-handed job:
the agent sweeps a book, the human fixes what the agent cannot. Before this there was
nowhere to put the handover. An agent that found twenty discontinuous paragraphs could
only say so in chat, which the user then had to turn back into navigation by hand; a
user who noticed a bad scan while working had nowhere to leave a note for themselves or
for the agent.

An item is a small typed record attached to a book, a page or a section, written by
either side and closed by either side.

## The vocabulary

Five kinds. Deliberately small: adding a sixth is one enum variant
(`models.rs::WorkItemKind`), one entry in `utils/workItems.ts::WORK_ITEM_KINDS` and one
Vue component under `src/projects/work/`.

| kind | means | scopes | element ids |
|---|---|---|---|
| `message` | a dispatch from one worker to another; done once read and acknowledged | book, page, section | no |
| `note` | a note to self, where self is whoever comes back to this page | book, page, section | no |
| `rescan` | this page, or these areas, is too poor to repair: scan it again | page | optional; none means the whole page |
| `fix_hocr` | the markup here is wrong, with instructions | page | required |
| `interpret_word` | I cannot read this word — what does it say? | page | required |

Rules enforced on the server, in `worknotes::validate`, not just in the interface:

- `rescan`, `fix_hocr` and `interpret_word` need `scope: "page"` and a page. A
  book-level "rescan this page" does not say which page.
- `fix_hocr` and `interpret_word` need at least one element id.
- A title is required and non-blank; the body is optional.
- Element ids are refused away from a page.

"Rescan this area" is not a sixth kind: it is `rescan` with carea ids. One tile renders
both cases.

### Scope and target

`scope` is a generic level name, not an identity; what an item points at is decided by
the ids in its target.

```jsonc
"target": {
  "scope": "page",            // "book" | "page" | "section"
  "page": "side-011",         // scan stem, null at book scope
  "section": null,            // Section.path_id, null elsewhere
  "element_ids": ["par_1_3"]  // carea/block/line/word ids, may be empty
}
```

Pages are keyed by **scan stem**, as routes, agent focus and hOCR paths already are. The
printed page name is looked up from `pagedata.json` for display, and the MCP tools
report both so an agent can say "page 11" while passing `side-011`. An agent may file
an item using either, because `add_work_items` resolves the page before storing it.

### Stale element ids

hOCR ids go stale: a merge, a split or a rescan renumbers them. So an item also carries
`excerpt`, what the text said when the item was written.

**Nothing detects, repairs or announces the drift.** A tile whose ids no longer resolve
says so and falls back to the excerpt; an id that resolves to nothing is never an error
anywhere in this feature. Whether the interface should flag an item as out of step with
its page, or the server should fix items up when a carea is deleted, is a planner
decision and has its own follow-up issue. The third possibility is that nothing should
happen at all, on the grounds that an item is expected to live for days and be worked
soon after it is filed.

## Storage

One file per project, `metadata/worknotes.json`, created on first write. A project with
no work items has no file.

```jsonc
{
  "version": 1,
  "next_id": 12,
  "items": [{
    "id": "wi-11",
    "kind": "fix_hocr",
    "status": "open",                       // "open" | "done"
    "target": { "scope": "page", "page": "side-011", "section": null,
                "element_ids": ["par_1_3", "par_1_4"] },
    "title": "Paragraph runs into the footnote",
    "body": "The block boundary sits one line too low.",
    "excerpt": "…hvilket ikke kan bestrides. 1 Se noten nedenfor.",
    "author": { "by": "agent", "label": "Claude Opus 5" },   // by: "human" | "agent"
    "audience": "human",                    // "human" | "agent" | "anyone"
    "created_at": "2026-12-12T09:14:03Z",   // RFC 3339, UTC throughout
    "updated_at": "2026-12-12T09:14:03Z",
    "closed_at": null,
    "closed_by": null,                      // "human" | "agent"
    "replies": [
      { "by": "human", "label": null, "at": "2026-12-12T10:02:11Z",
        "text": "Split done — check page 12 too." }
    ]
  }]
}
```

`next_id` gives short stable ids (`wi-11`), which matters because an agent cites them
back in prose; a number is never reused, so an id in an old transcript still means what
it meant, or nothing at all. `version` exists so a later shape change has something to
branch on. There is no migration machinery, and it is not a revision counter.

These are post-it notes, not source control. No history, no undo, and a delete leaves
nothing behind. The one concession to care is that **loading is fallible**, exactly as
`try_load_structure_db` is and for the same reason: a missing file is an empty database,
but unreadable JSON is an error, never silently an empty list that the next write would
make permanent.

### Lost updates: one lock, and nothing more

Axum serialises nothing. Two overlapping writes — the user ticking a note while an agent
files ten items — would both read the file, both mutate their own copy, and the second
rename would discard the first's work. The atomic rename prevents a torn file, not a
lost item.

The whole of the fix is `AppState::worknotes_lock`, one `std::sync::Mutex` held across
load → mutate → save inside `worknotes::with_worknotes`. Every write goes through that
one function, REST handlers and MCP tools alike, so there is no second path to the file
and nowhere that could forget the lock. The MCP tools run in the same process and share
`AppState`, which is the only reason this is cheap enough to be worth doing. A
`std::sync` mutex rather than Tokio's, because nothing inside the critical section
awaits. Reads need no lock: a save is a rename, so a reader sees either the whole old
file or the whole new one.

Nothing beyond that: no ETags, no `If-Match`, no optimistic-concurrency retry, no
history. `worknotes/tests.rs` has the test that fails without the lock — two threads
filing ten items each, and all twenty must survive.

Note that `pagedata.json` and `sectiondata.json` carry the same exposure today and are
not covered by this.

## Who may do what

Both sides get the full set of verbs.

| | create | reply | close / reopen | edit | delete |
|---|---|---|---|---|---|
| human (UI) | yes | yes | yes | yes | yes |
| agent (MCP) | yes | yes | yes | yes | yes |

Everything is attributable rather than refused, which is how the rest of the MCP surface
already behaves: closing records `closed_by`, every mutation stamps `updated_at`, and
`delete_work_item` returns the whole deleted item so a wrong deletion can be refiled
from the tool's own output. The guardrails for editing and deleting somebody else's item
live in the tool descriptions, not in a refusal.

## REST

Granular routes rather than one whole-file PUT: the interface and an agent write
concurrently, and a PUT of the whole database would quietly drop whatever the other side
had added since the page was loaded.

```
GET    /api/projects/{machine_name}/worknotes              → WorkNotes
POST   /api/projects/{machine_name}/worknotes              → the created item
PATCH  /api/projects/{machine_name}/worknotes/{id}         → the updated item
POST   /api/projects/{machine_name}/worknotes/{id}/replies → the updated item
DELETE /api/projects/{machine_name}/worknotes/{id}         → the deleted item
```

Every write through this API is attributed to `human`: it is the interface the person is
using. An agent never reaches it — it has the MCP tools, which stamp themselves.

## MCP

Six tools: `list_work_items`, `add_work_items`, `complete_work_item`,
`reply_to_work_item`, `update_work_item`, `delete_work_item`.

`add_work_items` is batched, like `assign_layouts` and `change_word_texts`: a sweep over
forty pages is one call, not forty, and if any item is refused none of them is filed, so
a refusal is always safe to correct and retry.

The server instructions in `mcp::get_info` tell an agent when to file rather than guess.
This is the missing half of the older "stop at the first page you cannot finish"
instruction: stopping is still right when the user is there, but an agent working
through many pages now files an item and carries on, then reports how many it filed.

## Interface

Overview became an index with two subpages, in the same shape as the Ingestor, Folios
and Codex groups — a shell view with named children and a subpage strip in the nav bar.

- `projects/ProjectView.vue` — the shell.
- `projects/SetupMode.vue` — what used to be `ProjectDetailView.vue`, unchanged.
- `projects/WorkMode.vue` — the work page: filters, a composer, and the items grouped by
  the page they are about.
- `projects/work/WorkItemCard.vue` — the shared chrome (id, kind, title, author, time,
  done tick, replies, reply box, edit, hand-over, delete), with one body component per
  kind: `NoteItem`, `MessageItem`, `RescanItem`, `FixHocrItem`, `InterpretWordItem`.
### The id on screen, and linking to one item

An agent cites ids in prose — "I filed wi-22 and closed wi-17" — so the id is printed
wherever an item is listed: the leading chip on a card, and a column in the navigator's
rows. Literally `wi-22`, not `#22` and not uppercased by the chip styling, because the
whole value of printing it is that it matches what the user has just read in chat
character for character, and it is left selectable so it can be pasted back in a reply.

Each card is also an anchor (`id="wi-22"`), and the Work page honours a `#wi-22` in the
address: it scrolls that card into view and flashes it. If the current filter would hide
the item, the filter is widened, exactly as filing a new item already does — the item
asked for beats the filter left behind. The wanted id is kept until the item has
actually been shown, because the items come from the app-level context and may not have
arrived when the page opens.

- `projects/work/WorkItemCrop.vue` — a crop of one element, on demand. The crop is done
  with CSS, not by the server: `?processed=true` masks the scan rather than resizing it,
  so hOCR coordinates are coordinates in that image and a window onto it is all that is
  needed. No new endpoint.

State lives in `composables/useWorkNotes.ts`, provided from `App.vue` so the nav bar can
badge the count from anywhere in the project. It has no timer: it refetches when the
project changes, after any write, and when the agent-focus sequence number moves —
an agent filing items while the user watches being the one case where the queue changes
without them touching anything. `composables/useWorkPreviews.ts` holds the page database
and one hOCR fetch per stem, shared by every tile on the page.

`utils/workItems.ts` holds the kind metadata, the filter and the display order as pure
functions, unit-tested in `workItems.spec.ts`. The page filter speaks the printed
page-range specs from `pageRanges.ts` (`i-x, 11-14`, dashed appendix names and all),
because that is what somebody holding the book has in front of them.

### The WorkItems side panel

`components/WorkItemsPanel.vue` is the third pane of the left sidebar in every page
workspace, under Pages and Sections, off by default and toggled from the nav bar like
the others (`PanelId` gained `work-items`). It is a navigator, not a second Work page:

- **Only what it can navigate to.** Page items, and only those whose page the book still
  holds. A book-scope note points at no page and a stale page cannot be reached, so when
  those are all there is the empty state says so and links to the Work page, rather than
  leaving a blank list to be read as "no work". When section workspaces arrive the same component takes a scope and swaps
  `pageQueue` for the section equivalent; that is the only change it needs.
- **A row is a button, with a link beside it.** `RouterLink`s to the Work page, at the
  item's anchor, sit at the end of each row and again in the expanded detail, as the
  replies count does. They are real `<a href>`s, and a sibling of the row button rather
  than nested inside it, so a modifier click opens the Work page in a second tab with
  the book still open in the first. Replying and editing live only on that page.
- **Clicking a row does both jobs.** It navigates the workspace to that page and opens
  the row, which is where the body, the element ids, the excerpt, a done tick and a link
  to the mode the item is worked in (`rescan` → Recognise, the rest → Edit) live. In
  fourteen rems a row is one line, so the detail has to be somewhere.
- **Previous/next sit in the sidebar lead**, beside the `Work (n)` label, which is the
  one part of the panel still on screen when the sidebar is folded shut. They step
  between *pages* with work, not items: several items on one page are one stop. They
  walk the whole filtered queue, not the visible rows, so "this page only" narrows the
  list without disabling the arrows. They do not wrap — an arrow that quietly returns to
  the front of the book reads as a bug the first time it happens — and the one with
  nowhere to go is disabled.
- **Four filters, no text search.** To do / done / all; written by me or by the AI;
  waiting on me or on the AI; and this page only. Each of the paired chips is a
  three-way: clicking the one that is lit turns it back off. "By" and "for" are separate
  questions — *what did the AI leave me* and *what did I ask the AI for* pick out
  different items, and the second is one I wrote. `WorkFilter` gained `author` for this,
  and the Work page offers it too.
- **The filter state does not persist**, though which panels are open does. A panel that
  reopens filtered down to nothing reads as an empty queue.

The items come from the same `useWorkNotes` context the nav-bar count uses, so opening
the panel costs no request, and an agent filing items while the panel is open refreshes
it along with everything else. The pages are passed in by the workspace, which already
has them.

## Still to come

1. **Section scope.** The model and the server take it; the composer offers only book
   and page, because there is no section picker yet and a free-text `path_id` field
   would be a trap. The side panel is written to take a scope the day there is a
   section workspace to show it in.
2. **Stale ids.** The planner decision described above.
3. **Section globs** in the filter, for when section scope arrives.
