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

- Rendering is local and in-process, via the PDFium library. See the
  [server README](../../Apps/AetherGraph/README.md) for the one-file install.
  A Settings option reserves the choice of offloading to a microservice later,
  for people who would rather spend a server's CPU than a laptop's.
- The source PDF is kept under `pages/sources/`, so a book can be re-rendered
  at a different resolution without uploading it again.
- Before importing, a page can be previewed at the chosen resolution next to
  whatever text the PDF already carries. The probe writes nothing, so judging a
  PDF costs no throwaway pages.
- Default resolution is 320 DPI, matching the resolution the OCR microservice
  tells Tesseract to assume.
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

**Not yet:** a born-digital PDF's embedded text is shown in the preview but not
imported. Turning it into hOCR, and a TextMode to review it in, are scheduled
separately.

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