# Folios Screen

**Status November 18th 2026: Low-level and per-page work is acceptable for now. A bridge-mode used for visualising and fixing paragraph flow between pages and areas was added. Folios will not be improved much from now on. Codex is the new work area.**

## Functionality

### OCR:

2026-07-28: Tesseract will be used as foundation and hOCR as the core format.

### Cropping:

No scanned file is ever changed after upload. Cropping is logical only.
However, files sent to Tesseract **will** be cropped on the fly, so Tesseract never sees anything outside the crop edges.

First, mark the crop areas for each page. Page cropping is an underestimated but simple and effective way to discard page
headers, footers, and scanning-edge artifacts. With a proper tool, it is quick to do and often beats automation hands down.

## UI

### Generic layout

Most views will build on a shared workspace component into which they slot their own specific tools
and other views.

- Left sidebar:
  - Page list
  - Section overview
- A central view split between left/rigth.
  - Page thumbnail grid.
  - Full page preview
- Right sidebar:
  - Tool buttons.
  - hOCR outline.

## Workflow

### Even/odd pages

In all modes, you can filter on **even/odd** pages, since pages from the same side of a page spread typically need to be
adjusted together.
I often make a rough ballpark adjustment of all pages first. Whether adjusting the top, bottom, left, or right edge, I still
need to adjust even pages differently from odd pages.
Very typically, the book “slides” away from the center position as the scanning process progresses. That is why I need a
tool for range-adjusting, for example, pages 200–400, with the strongest change around page 300.

### Mode: Crop

Once Crop mode begins, a session is started, and the current set of crop regions is captured.
Either cancel the session or accept the changes made to affected pages to write back the changes.

When entering Crop mode, the screen changes because the most important aspect of cropping is being able to quickly detect
whether you have come too close to an edge.

~~There are two view modes: full, showing all pages, and windowed, showing one row or column of pages that fit into a
horizontal or vertical view. In both cases, the view focuses on the edge being edited.~~
EDIT: We are happy with a single view mode showing all pages in a grid.

#### Tools

Crop-region editing has two tools:

- **Adjust tool**
- **Assign tool**

Both tools operate on the currently selected set of pages, filtered by the active even/odd page filter if one is enabled.

##### Adjust tool

The Adjust tool is for nudging edges of the selected pages. It is used for gradual correction across single or ranges of pages.

The magnet controls whether an adjustment is applied evenly or as a weighted effect across the selection.

When the magnet is off, the adjustment is applied uniformly to the affected pages.

When the magnet is on, the adjustment follows a selected weighting curve. This makes it possible to express gradual changes,
such as drift through a scan run, without having to adjust each page individually.

The magnet controls include:

- **Taper profile** — the shape of the weighting curve. 

The tool is intended for correcting drift, skewed batches, and gradual scanning-position changes.

##### Assign tool

The Assign tool sets crop-edge values directly.
Unlike the Adjust tool, it does not add to the existing values. It overwrites them.

This tool is intended for quick fixed-value resets, batch normalization, and cases where a group of pages should share
exactly the same crop boundaries.
Good for a rough ballpark starting point.

#### Keyboard shortcuts

| Shortcut | Function                           |
|----------|------------------------------------|
| ,        | Previous page                      |
| .        | Next page                          |
| ⎇ ,     | 10 pages back                      |
| ⎇ .     | 10 pages forward                   |
| ⇧        | Moves selected range endpoint      |
|          |                                    |
|          | CROP MODE                          |
|          |                                    |
|          | ALL TOOLS:                         |
| ⇧⎇↑      | Top edge edited                    |
| ⇧⎇↓      | Bottom edge edited                 |
| ⇧⎇←      | Left edge edited                   |
| ⇧⎇→      | Right edge edited                  |
|          |                                    |
|          | SINGLE ADJUST TOOL:                |
| ↑,↓      | Adjust top/bottom edge (if edited) |
| ←,→       | Adjust left/right edge (if edited) |



On PC use ^ instead of ⎇
⌘ currently not used

### Mode: Hint areas

Hinting before OCR scanning is worth the trouble (like cropping). 

**Dropcaps** will almost certainly throw Tesseract off its track.
**Images**, especially non-page-wide images, will usually also cause problems.
**Callouts** should also be marked and ignored during OCR scanning. They hold little intellectual value.
**Garbage** should typically also be removed to avoid the trouble later.
**Boxes** are for the page where Tesseract runs a line of the column straight
through an info box, joining text from two content areas into one. A Box is
whited out of the page like the rest, so the page's own lines stop at its edge,
and is then put through exactly the treatment a whole page gets: the same image
pipeline, the same recogniser, the same parser, with the page's other hints
applied inside it. Only the outer page container of the result is thrown away;
its content areas are merged back into the page, each placed by where it sits on
the paper. A Box can therefore hold dropcaps, images, callouts and garbage of
its own.

This hint was called a Block until December 2026, when the name was found to
clash with an hOCR block, which is a different thing entirely. Hints stored under
the old name are still read; one save writes the new one.

All these areas will be whited out before sending the page to the scanner. 
Dropcaps and images are then reinserted as best as possible after receiving the OCR scan.

A Box is a scanning-time device only. Once the page is recognised, what it
achieved lives on in the content areas themselves — which the user assigns to
flows and layouts — so nothing afterwards honours it: rescanning a carea or a
word inside a Box ignores it rather than handing the recogniser a blank, and
the processed scan — the Processing view in the canvas, and the crop a work item
shows — leaves a Box's region showing. The other four hints are honestly white
there, never having been read; a Box's text was read, and a reader asked to
judge one of its words needs to see it.

### Mode: Recognise regions

Select pages and send to Tesseract.
Set up ocr services and command line tools in Settings.

Recognition runs in one of two places, chosen in Settings and never mixed:

- **Local Tesseract.** AetherGraph runs an installed `tesseract` itself, as a
  straight command: `<binary> <image> stdout -l <language> <config>`. Settings
  takes the binary (blank means whatever `tesseract` resolves to on the path)
  and, optionally, a parameter file. With no parameter file AetherGraph writes
  its own, asserting `tessedit_create_hocr 1`, `hocr_font_info 0` and
  `user_defined_dpi 320` — the same three the microservice writes, so a page
  recognised here and a page recognised there come back shaped alike.
- **OCR microservice.** Pages go over HTTP to a server, with a second server
  used only while the first is unreachable. This is the route for a machine
  with more CPU than the one running AetherGraph.

The choice is exclusive on purpose: a local run never quietly becomes a remote
one, and a configured server is never bypassed. If the selected backend cannot
be used the scan refuses and says why, rather than silently recognising
somewhere else.

Running Tesseract under Docker, podman, or anything else that is not a straight
command is the microservice's business, not AetherGraph's. The microservice
already generalises the invocation into a command template
(`config_examples/tesseract_native.toml` and `tesseract_docker.toml`);
duplicating that here would mean two places to configure one thing and no clear
answer about which of them ran.

### Mode: Assist - intelligent editing

A toolset for working on multiple pages at a time.

Tools:
- Auto-assign layout to CAREAs
- Auto-assign flow to CAREAs
- MCP-assisted layout and flow assignment, described below

These are essential to get out of the way before manually editing single pages.

Go to Overview to set up the book's layouts and flows.

#### Layouts: described in prose, assigned over MCP

2026-12-05: Each layout now carries a **description** alongside its name, written by
the user in the project Overview: plain prose saying which area of the page the layout
occupies. Assigning CAREAs to layouts is done by an agent over the MCP server, which
reads those descriptions, looks at the page's CAREA boxes, and assigns them one page at
a time while this screen follows along. The agent leaves CAREAs that already have a
layout alone unless told otherwise, so the user and the agent can ping-pong through a
book. When a page cannot be assigned — usually because one CAREA has grabbed a margin
and a column at once — the agent stops there and shows the page in Edit mode rather than
guessing.

This replaces, for now, the planned JSON description of where a layout sits
horizontally and vertically. Prose plus an agent's judgement is far cheaper to build,
and the point of doing it this way first is to find out how far it gets us before
committing to a geometric system.

2026-12-06: The agent can now also **merge** CAREAs while assigning them, which is the
other half of the same decision — the recogniser routinely cuts one column into several
CAREAs, and the user doing this by hand selects them, ticks *merge* and presses the
layout key in one action. Each assignment is now a group of CAREAs plus the layout they
become.

To judge which CAREAs belong together the agent is given geometry rather than left to
guess. `get_page` reports `carea_clusters`: the page's CAREAs grouped by the horizontal
space they share, with page-wide bands held apart from the columns, each vertical gap
expressed in multiples of the page's body leading, and a flag for whether a group is
consecutive in document order. The same thing is available over
`GET /api/projects/{machine_name}/pages/{stem}/hocr/careas/clusters`, with the thresholds
as query parameters, which is how to look at a page that clusters oddly.

Merging is held to a stricter rule than assigning, because it cannot be undone except by
restoring the whole page from its OCR output and because it keeps only the first CAREA's
id, flow and layout. A merge that would discard a layout or a flow somebody chose is
refused outright rather than skipped, and a group that is not consecutive in document
order fails the whole call rather than leaving the page half-way through a decision. The
commonest reason a column is not consecutive is that a heading spans it, in which case
the honest result is two CAREAs both carrying that layout.

Still unplanned: the geometric layout description and the UI tools to adjust it. The
*Auto-assign layout* button is a stub, left in place for that later system.

#### Flows: described in prose, assigned over MCP

2026-12-13: Flows now get the same treatment, with a **description** of their own in the
project Overview and an `assign_flows` MCP tool beside `assign_layouts`. The two are
deliberately separate tools, because they are decided from different evidence. A layout
is read off a CAREA's box; a flow is read off what the text in it *is*, which is why a
flow description says what the stream contains and how it is set — "the footnotes at the
foot of the text block, smaller than the body and separated by a rule" — rather than
where it sits. `get_page` already gives the agent each CAREA's blocks with their kind and
text, which is that evidence.

`assign_flows` merges as well, mirroring the *merge* tick on the (W) tool, but geometry
is weaker evidence here: two CAREAs sharing a column can perfectly well be body text and
a footnote, so a shared cluster is not on its own a reason to merge. The refusals are the
mirror image of the layout tool's. Because a merge keeps only the first CAREA's id, flow
and layout, each tool guards the name it is *not* setting: `assign_layouts` refuses a
group whose CAREAs are in different flows, and `assign_flows` refuses one whose CAREAs
are in different layouts.

Flows and layouts are therefore two passes over a page, not one. The only ordering
constraint is that a pass which merged anything leaves the consumed CAREA ids stale, so
the page has to be read again before the other pass.

Still unplanned: the *Auto-assign flow* button remains the old wholesale behaviour,
handing every unassigned CAREA the first flow in the project.

### Mode: Edit - manual editing

A toolset for working on one page at a time.

This mode will be documented later. It has already evolved substantially and further development
happens continually, often without updating this document.

Tools available:
Add/remove/join/split CAREAS, BLOCKS (paragraphs, images), LINES, WORDS.
Change carea layout: Layouts must be set up in the project Overview.
Change carea flow: Flows must be set up in the project Overview.
Change block type: Part, H1, ... H6, P, IMG, TBL, LST (table and list are for the future)

#### Main tools:

Master tools and keyboard:

(Q) - Change carea layout:

- (1), (2), ... Change selected CAREAs to the layout preset that one must set up in the project Overview.
  - If 'merge' is ✔️then all selected will be merged into one and changed.

(W) - Change carea flow:

- (1), (2), ... Change selected CAREAs to the flow preset that one must set up in the project Overview.
  - If 'merge' is ✔️then all selected will be merged into one and changed.
- The same thing is available to an agent over MCP as `assign_flows`, from the flow
  descriptions written in the Overview. See *Mode: Assist* above.

(E) - Edit

Primary tool:

- (1) - Edit CAREA
- (2) - Edit BLOCK
- (3) - Edit LINE
- (4) - Edit WORD

Secondary tool:

- (A) - Add
- (S) - Select
- (D) - Delete / remove
- (F) - Context tool
- (H) - Split
- (J) - Join

(R) - Block:

- (1) - H1
- (2) - H2
- ...
- (6) - H6
- (7) - P
- (0) - Part
  - If 'merge' is ✔️then all selected will be merged into one and changed. Note that parent careas may need to merge too.

The Q, W and R tools all select something (either a CAREA or a BLOCK) and change the given attribute.
If merging is desired, the backend will first merge them together into one and then assign their new attribute and do
whatever changes are required in hOCR and databases to accomplish the result.


#### Section workflow

The project contains a single section database like it contains a page database (both json files).

As blocks are converted to headlines (Part, H1, ... H6), the section view in the left sidebar
should indicate that new subsections can be added to the database.
Similarly when a section is deleted, the section view in the left sidebar
should indicate that existing subsections should be removed from the database.

Section interaction on a per-page workflow should be limited. Go to Codex to work on sections.


### Mode: Bridge

Bridge mode is for bridging together paragraphs that have been split over two or more pages.
To do that effectively, you need to be able to see the current page up against the previous and next page.

Initially this will be more like a hinting mode. The hints are applied during the building process into a whole.

Select a block and hit ⇧↑ to toggle continuation with previous block in the flow.
Select a block and hit ⇧↓ to toggle continuation with next block in the flow.

In both cases a clear visual indicator should make it clear that this is a continuation.

The mode must have multi-page intelligence. It should look in the previous/next page with a block in the same flow and mark the visual indicator red or green depending on the existence of a matching counter-block.

### Mode: Correct

Correct mode is a text-centric page for correcting OCR errors by hand or by clever tools.

To be planned...
