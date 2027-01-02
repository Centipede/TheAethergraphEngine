# Bindery Screen

**Status December 27th 2026: Export mode implemented, Markdown only**

In the Bindery the user exports the whole book. Where the Codex works a section
at a time, the Bindery works on the book: there is no current page and no
current section, and no row to pick.

## What it presumes

The Bindery compiles nothing. Everything that decides what a section *says* —
which blocks carry it, how its lines join across a page turn, which heading
level it gets — was settled in `Codex → Compile` and written to
`sections/compilations/<path_full>/section.md`. The Bindery reads those files
and the section tree, and nothing else: it never opens a page, never parses
hOCR and never crops a picture.

That is deliberate. Compiling is watched work — the operator reads the prose
against the scan while they do it — and an export that quietly compiled forty
sections would be doing that work with nobody looking. So the export says which
sections are missing and goes ahead with the rest.

A section that has not been compiled contributes its heading, taken from its
depth in the tree, and no text. It is never dropped: leaving it out would move
its subsections up under the heading before it, and the book would read as
saying something it does not.

## Export mode

Two buttons, one text, and the difference is only where a section's subsections
go.

**Markdown — one file.** The whole book in reading order, in
`<machine_name>.md`. Each section's compilation follows the one before it, with
a blank line between, so the heading ladder the Codex rendered carries the
nesting.

**Markdown — sectioned.** One file per section, named `<path_full>.md`, in a
flat folder. Each holds that section's own text and then a `## Contents` list
linking to the sections below it. `index.md` is the way in: the book's name and
its top-level sections.

Both open with YAML front matter — title, authors, date — rather than an `# H1`,
which would fight the book's own top level for the same rung.

## Where it writes

`exports/`, beside `projects/`: `EXPORTS_DIR`, else the sibling of the projects
directory. Beside rather than inside, because an export is not part of a book —
it is made to be handed to something else, and a folder the operator can hand
over whole is worth more than one buried in the project it came from.

    exports/<machine_name>/markdown-single/
    exports/<machine_name>/markdown-sections/

A format's folder is rebuilt on every run, never merged into: everything in it
is derived, so a section dropped from the tree should not survive in it. The
other format's folder is left alone.

Pictures go in one `images/` folder beside the Markdown, however many sections
they came from. A crop is named `<page>-<block_id>.jpg`, which is unique across
a book, so the `![..](images/..)` links the compilations already hold keep
pointing at their pictures unchanged.

## What the screen says

The table is the book's spine: every section in reading order, orphans and
everything under them already dropped, with one question asked of each.

- **yes** — compiled, and the compilation is current.
- **stale** — compiled, but before the pages or the tree last moved. The text
  is in the export; it is behind the book. Read from the file dates alone:
  a mapping younger than the `section.md` beside it means the compile has not
  been run since.
- **not yet** — the section carries content that nobody has compiled. The one
  row the operator has to do something about, and the one that is marked.
- **no content** — the section holds no blocks at all: an empty parent above
  its chapters, a flow nothing is filed under. Nothing to do about it.

## API

    GET  /api/projects/{machine_name}/exports          the spine, as above
    POST /api/projects/{machine_name}/exports/{mode}   writes, and reports

`mode` is `markdown-single` or `markdown-sections` — the URL segment and the
folder name are the same string, so an export lands in a folder named after the
button that made it.

## Not yet

No MCP tool: an export is the operator's decision about a finished book. No
download from the browser — the files are on the server's disk, which is where
the next thing to read them will look. No format but Markdown.
