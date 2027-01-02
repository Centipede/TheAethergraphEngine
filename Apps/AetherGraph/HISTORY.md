# History

All notable changes to this project will be documented in this file.

## Unreleased

### Features
- **Hints over MCP, in bulk**: An agent can now mark regions for the recogniser itself,
  with `add_hints` and `remove_hints`. All five kinds are available — `dropcap`, `image`,
  `callout`, `garbage` and `box` — and both tools take a whole sweep in one call, across
  as many pages as it covers: the page database is written once for the batch and the
  structure and mapping syncs run once after it. Areas are given as plain
  `[left, top, right, bottom]` rectangles in original scan pixels, which is the space
  `get_page` already reports every carea, block, line and word in, so a rectangle read
  off the page can be handed straight back with no conversion. They are judged against
  the scan rather than the crop, because the scanning margin is exactly where `garbage`
  lives. A refused entry refuses the whole call, names which entry it was and writes
  nothing. `get_page` now numbers each hint, which is how a removal addresses one.
  Because a hint is input to the *recogniser*, it changes nothing on a page that has
  already been recognised until Recognise is run on it again, so the answer says which
  pages are waiting and the new `hints` guide topic tells the agent to file a `rescan`
  work item for each one.
- **A second PDF renderer, so PDF import works on macOS**: Pages can now be rasterised
  by [Hayro](https://github.com/LaurenzV/hayro), a PDF renderer written in pure Rust and
  compiled into the server. There is nothing to install and no platform gate, which
  matters because macOS refuses to load PDFium's shared library at all and offers the
  user no obvious override — PDF import was simply dead there. Hayro is now the default.
  PDFium stays, selectable in Settings, because it remains the only backend that can
  take a PDF's *own* text layer: Hayro has no text-extraction API, so "Also import the
  PDF's text layer" and *Take from PDF* are disabled on it and say why. It can still
  detect a text layer and report which kind, so a reader is told what switching
  renderer would buy them. A `settings.toml` that names the old `local` backend loads
  unchanged as PDFium.
- **Flow descriptions and MCP-assisted assignment**: Flows now carry a prose
  description in the project Overview the way layouts do, and a new MCP tool,
  `assign_flows`, lets an agent read them and assign CAREAs to reading streams. It is a
  separate tool from `assign_layouts` on purpose: a layout is decided from where a CAREA
  sits, a flow from what the text in it is, so a flow description says what the stream
  contains and how it is set rather than where it is, and the agent matches it against
  the CAREA's own blocks and their text. `assign_flows` can merge CAREAs as it goes, like
  the (W) tool's *merge* tick, though a shared column is weak evidence for a flow — body
  text and a footnote share one. Because a merge keeps only the first CAREA's id, flow
  and layout, each tool refuses a merge that would discard the name it is not itself
  setting: `assign_layouts` will not merge across flows, and `assign_flows` will not
  merge across layouts. CAREAs that already have a flow are left alone unless the user
  has asked for existing assignments to be changed. `get_project` now returns each flow
  as a name and a description rather than a bare name.
- **Layout descriptions and MCP-assisted assignment**: Each named layout now carries a
  prose description, written in the project Overview, saying which area of the page it
  occupies. A new MCP tool, `assign_layouts`, lets an agent read those descriptions,
  look at a page's CAREA boxes and assign them, working through a range of pages one at
  a time with the user's view following along. CAREAs that already have a layout are
  left untouched unless the user has asked for existing assignments to be changed, so an
  agent run cannot quietly undo hand-assigned work, and the agent stops at the first
  page whose CAREAs need fixing by hand rather than guessing. `get_page` also reports
  the page's crop rectangle, so positions are judged against the printed page rather
  than the raw scan.
- **CAREA clustering and merging over MCP**: `assign_layouts` can now merge a group of
  CAREAs into one as it assigns them — the same action as selecting several CAREAs in
  Edit mode, ticking *merge* and pressing a layout key — because consolidating a column
  the recogniser cut into several CAREAs is part of the same decision as naming it. To
  judge which CAREAs belong together, the agent is given geometry rather than left to
  guess: `get_page` now groups the page's CAREAs by the horizontal space they share,
  holding page-wide bands apart from the columns so that one band crossing the page
  cannot chain every column together, and reports each vertical gap in multiples of the
  page's body leading, how the edges of each pair line up, and whether a group is
  consecutive in document order. The same grouping is available on its own over
  `GET /api/projects/{machine_name}/pages/{stem}/hocr/careas/clusters`, with the
  clustering thresholds as query parameters. Merging is held to a stricter rule than
  assigning, because it keeps only the first CAREA's id, flow and layout and cannot be
  undone except by restoring the whole page from its OCR output: a merge that would
  discard a layout or a flow somebody chose is refused outright rather than skipped, and
  a group that is not consecutive in document order fails the whole call and names the
  CAREA that is in the way, rather than leaving the page half-way through a decision.
- **Local Tesseract OCR**: Recognition can now run against a locally installed
  `tesseract` instead of the OCR microservice, chosen in Settings. Takes the
  path to the binary and, optionally, a Tesseract parameter file to use in place
  of the one AetherGraph writes. Settings reports the binary's version and
  installed languages, so a missing install is visible before a scan. The choice
  is exclusive: neither backend silently stands in for the other, and a scan that
  cannot use the selected one refuses and says why.
- Import a PDF's text layer as hOCR, either at import time or from Folios →
  Recognise with *Take from PDF*, where the page's crop and hints are
  respected. Invisible OCR layers are reported as such rather than imported
  by default.
- **PDF Import**: Ingest pages directly from a PDF. Pages are rasterised into ordinary scans, with a preview of the render and of any embedded text before importing, and a user-controlled filename pattern so a PDF can be appended to a book that already has pages.
- **Book Structure Database**: Initial implementation of the backend database to handle document structural hierarchy.
- **Codex Modes**: Added new Codex Edit and Script modes for advanced document processing.
- **Section Outline**: Introduced a structural SectionOutline widget to visualize and manage document sections.
- **Assist Mode**: Replaced Inspect Mode with Assist Mode, introducing stubs for auto-layout and flow.
- **hOCR Enhancements**: Added support for flow and layout hints in hOCR CAREA data.

### Removed
- The **Native/Docker "local command format"** setting, which was stored and
  returned by the API but never acted on, and described a choice that belongs to
  the OCR microservice rather than to AetherGraph. Settings files still carrying
  `ocr_command_format` load unchanged and keep using the microservice; the key is
  dropped the next time settings are saved.

### UI/UX
- **Settings layout**: Widened to match the Projects page and split into cards —
  API keys in one column, Tesseract OCR and PDF rendering in another — reflowing
  to a single column on a narrow window.
- **Keyboard-Aligned Layout**: Rearranged various buttons to better match their corresponding physical keyboard placement.
- **Contextual Tools**: Added a 'page' OCR tool that displays Restore options only when in page mode.
- **UI Consolidation**: Condensed several interface elements to improve workspace efficiency.

### Functional Changes
- `has_unsaved_edits` is now **`has_edits`**, in the API, the MCP tools and the
  interface. The flag compares a page against its OCR output, so the old name suggested
  a pending save that has never existed: both copies are always on disk.

---

## v0.2.0 (2026-08-14)

### Features
- **Multi-Language OCR**: Support for multiple Tesseract languages and preservation of hOCR language attributes.
- **Bulk Operations**: Implemented bulk merge operations for careas and blocks in the OCR editor.
- **OCR Rescan**: Added ability to rescan selected careas while respecting page crops and blotting out images.
- **Automatic Carea Creation**: Improved OCR workflow with automatic carea creation and multi-item reordering.
- **Page Management**: Added functionality to rename and renumber pages within the Ingestor.
- **OCR Batching**: Support for batching OCR requests to improve processing efficiency.
- **New Edit Mode**: Introduced a comprehensive Edit Mode with panel toggles and a detailed hOCR outline.

### UI/UX
- **Grayscale Visualization**: Used grayscale colors for crop visualization in Inspect and Recognise modes.
- **Workflow Improvements**: Automatically select added careas/blocks; implemented hover indications and expand/collapse in hOCR outline.
- **Split-Screen Preview**: Refactored Page Workspace to include a dedicated Page Preview component with a split-screen layout.

### Keyboard Shortcuts
- **Immediate Actions**: Added Shift+J (Join) and Shift+D (Remove) shortcuts for immediate execution on active selections.
- **Shortcut Refresh**: Updated Edit Mode keyboard shortcuts: Q (flow), W (layout), E (levels 1-4 / tools A-J), and R (block types 0-7).

### Functional Changes
- **hOCR Parser Refactor**: Enhanced the parser to handle `<img>` blocks and preserve additional hOCR tags.
- **Backend Improvements**: Implemented backend logic for moving blocks (up/down) and changing block types.
- **Sort Order Preservation**: Corrected multi-item move operations to preserve document order.

---

## v0.1.0 (2026-06-21)

### Features
- **Initial Release**: The first public release of the AetherGraph Engine.
- **Project Management**: Full suite for creating projects, editing metadata, and managing project folders.
- **Page Ingestion**: Robust image ingestion with thumbnails, full-image zoom, and batch support.
- **Folios Crop Mode**: Dedicated tool for page cropping with edge strip display and adjustment tools.
- **OCR Integration**: Integration with a dedicated Tesseract OCR microservice for document transcription.
- **Secure Settings**: Implementation of secure API key storage for external services.

### UI/UX
- **Unified Interface**: Single-bundle Vue-based UI encompassing Projects, Settings, and Folios views.
- **Filtering & Tools**: Even/odd page filters in Crop Mode and an Assign tool for rapid page naming.
- **Performance**: Optimized page transitions to minimize flicker during reloads.

### Keyboard Shortcuts
- **Navigation**: Introduced `,` (comma) and `.` (period) for quick page navigation.
- **Selection**: Implemented ⌘/⌃-click for range selection in page views.

### Functional Changes
- **Architecture**: Established Rust/Axum backend architecture to serve the API and embedded static assets.
- **OCR Service**: Developed a decoupled OCR microservice with deployment scripts.
- **Storage Model**: Defined the initial project and hOCR storage formats.
