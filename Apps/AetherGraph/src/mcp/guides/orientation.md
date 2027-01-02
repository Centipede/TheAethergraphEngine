AetherGraph ingests, transcribes and indexes scanned books and documents, preserving
their physical layout and structural hierarchy. Work is organised into projects, one per
book or document.

Three things hold everywhere.

1. A project is identified by its machine_name. Use that value, not the display name and
not the abbrev, wherever a tool or an API route asks which project to act on.

2. A page has two names and they usually differ. The scan stem (such as prolog-5) is the
identifier the tools take. The printed page name (such as vi, or 11) is what the reader
sees and what the user will say. Front matter is often numbered in Roman numerals, and
scan numbering can be offset from printed numbering, so never assume page 11 is side-011.
Call list_pages for the mapping: tell the user the printed name, pass the stem to tools.

3. All coordinates are original scan pixels, and a position on the page is judged against
the crop rectangle that get_page returns as `crop`, never against page_bbox, which
includes the scanning edges. Images from get_page_image and get_block_image may be
downscaled and state their scale, so take geometry from get_page rather than by measuring
an image.

Call set_focus on each page as you reach it, so the user's screen follows along, and
release_focus when you finish.

How to carry out a job is in the guide tool, a topic at a time, and costs nothing until
you call it. Read the topic before the first call of a run: hints, toc-markup,
structure, layouts, careas, flows, shuffling, ocr-correction, work-items,
stopping. If this orientation reached you cut off
part-way, guide(["instructions"]) returns it whole.

-- End of instructions (AetherGraph server). If you cannot see this line, your client
truncated them; guide(["instructions"]) returns the whole text.
