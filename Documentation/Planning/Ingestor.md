# Ingestor Screen

**Status July 28th 2026: Basic functionality is complete.**

**Status December 3rd 2026: Import from PDF is implemented.**

Once an empty book or document has been created, raw scans need to be loaded into the project.

## Workflow

- Ingest pages into a book from scanned image files or PDFs.
- Name pages. Books can use many strategies that make this nontrivial:
  - Blank pages, including pages in the middle of the book.
  - Front matter with Roman numerals.
  - Alternative naming schemes, such as A-1, A-2, etc.
- Preview:
  - Typographical areas, such as columns and floats.
  - Paragraph sectioning.
  - Temporary values assigned in a scripting environment.

## Import from PDF

A PDF is an *import source*, not a storage format. Its pages are rasterized
into `pages/scans/` as ordinary images, and from that point the book is
indistinguishable from one assembled out of scanned JPEGs — cropping, hints,
OCR, hOCR and the structure database need to know nothing about PDFs.

- Rendering is local and in-process. There are two renderers, and they are
  peers rather than one superseding the other:
  - **Hayro** is pure Rust, compiled into the server. Nothing to install, works
    on every platform, and it is the default. It cannot take a PDF's own text
    layer, though it can detect that one is there and say which kind.
  - **PDFium** is Chromium's renderer, loaded from a shared library the user
    fetches once. It is the only one that can hand back the PDF's own
    characters. macOS will not load it at all: Gatekeeper refuses an unsigned
    third-party `.dylib` and offers no obvious override, and we are not going to
    ask anyone to weaken their machine to import a PDF. That refusal is why
    there are two renderers.

  See the [server README](../../Apps/AetherGraph/README.md) for the PDFium
  install. A Settings option reserves the choice of offloading to a microservice
  later, for people who would rather spend a server's CPU than a laptop's.
- The source PDF is kept under `pages/sources/`, so a book can be re-rendered
  at a different resolution without uploading it again.
- Before importing, a page can be previewed at the chosen resolution next to
  whatever text the PDF already carries. The probe writes nothing, so judging a
  PDF costs no throwaway pages.
- Default resolution is 300 DPI. 320 would match what the OCR microservice
  tells Tesseract to assume, but 300 trades a little of that agreement for
  noticeably smaller pages; it is settable per import either way.
- Default format is PNG. These images are generated once and then OCR'd, and
  JPEG artefacts around glyphs cost recognition accuracy.

### Page naming on import

Because a PDF is often appended to a book that already has pages, the importer
does not invent its own numbering. The user gives the filename the *first*
imported page should get, e.g. `seite-437`, and the rest follows: the prefix,
the starting number and the zero-padding width are all read from it.

Numbering works by offset rather than by position —
`offset = start − first selected page`, then each page is
`pdf page index + offset`. For a contiguous selection that is the same as
counting up, but when the selection skips pages the gaps are preserved in the
numbering, which is what the "spotting missing pages" work above wants.

The field is prefilled by continuing the project's existing numbering, so
appending to a book whose last scan is `side-476` offers `side-477`. If the
chosen numbering would collide with scans the project already has, the import
is refused and the conflicting names are listed; it is never silently renamed.

Note this names the scan *file*, which is the page's identity on disk. The
printed page name (`i`, `ii`, `1`, `A-1`) remains a separate field, assigned
afterward with the page-list tools above.

### Taking the PDF's text instead of recognising it

A born-digital PDF already knows every character and where it sits, so there is
nothing to recognise. What it does not know is structure — PDF has no notion of
a word, a line, a paragraph or a column — so the importer rebuilds that: glyphs
are grouped into words on spacing, into lines on their shared baseline, into
paragraphs on vertical gaps and indentation, and into columns when an empty
gutter runs down the page. Tables and lists come through as ordinary
paragraphs.

**This needs the PDFium backend.** Hayro exposes no text-extraction API, so on
Hayro both entry points are disabled and say why rather than producing quietly
wrong hOCR. It still reports *whether* a text layer is present and which kind,
so the reader is told what switching renderer would buy them instead of being
left to guess.

That is a deferral rather than a limit of the renderer: Hayro's interpreter does
hand a `Device` enough per-glyph geometry to rebuild the harvest step, and the
grouping above would be reused untouched. What stands in the way is composed
characters and recovering a reliable font size, not missing data. See
[PDF-Text-Extraction.md](PDF-Text-Extraction.md) for the API survey, the three
open problems and a staged way in.

There are two ways in, because they are good at different moments:

* **At import**, a checkbox on the PDF dialog. Whole pages only — a page being
  imported has no crop and no hints yet, so there is nothing to respect.
* **In Folios → Recognise**, a *Take from PDF* button beside *Scan selected*.
  By then the book has been cropped and hinted, and the same marks that steer
  Tesseract steer this: text outside the crop is dropped, text under any hint
  is dropped, and the dropcaps and images marked by hand come back as
  structure. A dropcap the user has not marked is found by its size — one
  oversized capital standing among small ones, as against a *run* of large
  glyphs, which is a heading and is left alone.

Either way the result is an ordinary `original.html`, indistinguishable from a
Tesseract run except that the characters are exact and carry a confidence of
100. Running it again replaces the page's hOCR, and refuses without `force`
when a page has been edited — the same bargain as a rescan. Only one of the
two may run at a time, since both rewrite the same file.

**Which text a PDF carries is reported, not assumed.** Text drawn on the page
is the typesetter's own. Text drawn in an *invisible* render mode is somebody
else's OCR painted over a scan, and is usually worse than a fresh pass — so the
import dialog names the difference, leaves the checkbox off for an invisible
layer, and shows the extracted text in the preview so it can be judged rather
than trusted.

**Not yet:** a TextMode to review imported text in is scheduled separately.

## UI

### Book editing page

- A left sidebar with a page list: page names, image names, and batch import.
- A central split-screen view: left = thumbnails, right = full page.
- Tool buttons.

#### Page list

- Select ranges.
- Assign page numbers or names to a selected range, starting from the first number/name.
- Insert, append, and remove pages.

If importing pages with names such as `scan001.jpg`, `scan002.jpg`, etc., page-related work consists of:

- Assigning proper names: i, ii, iii, iv, etc., followed by 1, 2, 3, etc.
- Rearranging pages if scanning did not occur in order.
- Spotting missing pages and duplicates.

#### Keyboard shortcuts

| Shortcut | Function                      |
|---------|-------------------------------|
| ,       | Previous page                 |
| .       | Next page                     |
| ⎇ ,     | 10 pages back                 |
| ⎇ .     | 10 pages forward              |
| ⇧        | Moves selected range endpoint |

## Preliminary lessons from the test project

The test project, see the main [README](../../README.md), was built using regular Python/Django over PostgreSQL, with BeautifulSoup for
HTML processing of hOCR data.

Django and PostgreSQL are fine for regular use, but my takeaway is that I would prefer something faster and less
memory-hungry, at least for this part of the application. I had to change my Proxmox server to use containers only, not VMs,
to save memory.

Considering:

- **Rust for the web server, raw files for the data repository, and Vue for the frontend.** Chosen for now.
- Go for the web server, PostgreSQL for the data repository, and regular HTML, htmx, and Alpine.js for the frontend.
- Sticking to Django but trying to optimize it.