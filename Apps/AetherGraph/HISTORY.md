# History

All notable changes to this project will be documented in this file.

## Unreleased

### Features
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
