# Agent Files

**Status December 17th 2026: implemented. `agent/NOTES.md`, `agent/tools/` and the shared
`CLAUDE.md` are readable and editable from the interface — a project's Agent page and a
panel on the project list.**

These three files were not designed. They appeared on their own, in the first weeks of
real MCP use, and this document writes down what the agent and its user settled on
between them. The server did not know about any of them until now: the only thing new
here is that the person can see them.

## How AetherGraph is actually run

On one machine, by one person, with the agent started in the same folder as the server.
The agent therefore has the projects directory on its own disk. It reads `pages/hocr/`
directly, writes Python against it, and uses MCP for the things that need the server's
view of the book — page order, layout, flows, work items.

That is the user's choice and it works well. It will not survive a server/client split,
where the agent is on one machine and the projects on another; the files below are then
the server's to serve, not the agent's to open, and this REST surface is already the
shape that would be needed. Nothing here assumes the two are on the same disk.

## The three files

```
projects/
  CLAUDE.md                     what holds for every book here
  <machine-name>/
    agent/
      NOTES.md                  what was learned about this book
      tools/                    scripts worth keeping for next time
```

`CLAUDE.md` is the first thing the agent reads, and mostly says where to look next:
check `<project>/agent/NOTES.md` before starting on a book.

`NOTES.md` is the standing brief on one book — how its pages are named, which column to
read first, where the footnotes sit, what the OCR reliably gets wrong. It is prose,
because its reader is a language model, and the agent rereads it at the start of every
session.

`tools/` is a scratch folder of scripts the agent wrote and expects to want again.

The folder is `agent`, singular. There is no second spelling to support.

## Not work items

A [work item](WorkItems.md) is a post-it: it names a page, and it is thrown away once
that page is dealt with. These notes are the opposite — they accumulate and they are
reread. So they stay as Markdown in the place the agent already puts them, and the
server neither reformats them nor moves them into a database of its own.

## What the interface does

A project's **Agent** page, beside Setup and Work:

- `agent/NOTES.md` in a plain textarea, with Save, Revert and Reload. Source, not a
  rendered view: the person is correcting a file the agent reads back verbatim, and
  should see what it will see.
- A list of `agent/tools/`, with sizes and times, each file openable read-only. Editing
  someone else's Python in a textarea is not the way to change it, and deleting is a
  file-manager job.

The project list carries the same editor for `CLAUDE.md`, in a panel that is collapsed
until it is opened.

## Two writers, no lock

The agent writes `NOTES.md` with its own file tools, which this process knows nothing
about, so a mutex in the server would guard exactly one of the two writers. Instead:

- A read returns the file's modification time and length.
- A save sends both back as `base_modified` and `base_bytes`. If either has moved, the
  save is refused with **409** and nothing is written. The message names the file and
  says the agent probably wrote it.
- The page then offers to reload and drop the edit, or to save over it anyway — which
  rereads the file to get a base the server will accept, so overwriting is a decision
  rather than an accident.
- Times are truncated to the second, which a rewrite inside one second would slip past;
  the length check is what covers that case in practice.
- Writes are a temp file plus a rename, so a reader — agent or browser — never sees half
  a file.

## Limits

Deliberate, and the reason they exist is that this is a folder the agent writes into
unsupervised:

- A note over 1 MiB is reported, not loaded. It has stopped being prose.
- A tool file over 256 KiB is listed with its size but not served.
- `tools/` is walked three levels deep, 200 files at most; a listing that was cut short
  says so.
- Symlinks are listed as the files they are and never followed. A path from the browser
  must be made of plain components, and both ends are canonicalised and compared before
  anything is opened.

## REST

| method | path | |
|---|---|---|
| GET, PUT | `/api/agent/notes` | the shared `CLAUDE.md` |
| GET | `/api/projects/{machine}/agent` | notes and tools together, for the page's first load |
| GET, PUT | `/api/projects/{machine}/agent/notes` | `agent/NOTES.md` |
| GET | `/api/projects/{machine}/agent/tools` | the listing |
| GET | `/api/projects/{machine}/agent/tools/{path}` | one script, as text |

A whole-file PUT, unlike work items, which are written item by item: a Markdown note has
no items to append, and the lost-update problem a whole-file PUT would otherwise bring is
what the modification time above is for.

## Still to come

- No MCP tools for these files. The agent has the filesystem, and giving it a second
  path to a file it already owns would only add a way for the two to disagree. A
  server/client split changes that answer.
- ~~No rendered Markdown.~~ Done. Reading a long note turned out to be the common case,
  so `NotesEditor` has a Read/Edit toggle and opens rendered when the file exists. The
  rendering is `src/utils/renderMarkdown.ts` -- `marked` to parse, DOMPurify to
  sanitize -- which is the app's only route from text to `v-html`.
  `assets/markdown.css` styles what comes out of it. Sanitizing is not ceremony here: a note is
  written by an agent out of the text of a scanned book, so a page of OCR is upstream of
  that function.
- Nothing creates `agent/` for the agent. It makes the folder itself; the page only
  offers to write the first `NOTES.md`.
