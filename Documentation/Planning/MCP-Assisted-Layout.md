# MCP-Assisted Layout Assignment

**Status December 6th 2026: Notes from a live agent run assigning layouts to pages 11-15
of the `other-project` book via the MCP tools. Written as a hand-off for the next
development pass. Everything below was hit in practice, not theorised.**

The run itself succeeded: all five pages ended fully assigned, with four carea merges.
What follows is what got in the way, what the agent could not decide on its own, and
what the tools did well enough to keep.

## 1. The photo white-out problem

**This is the one worth fixing first.**

When the user hints that a region holds a photo, the region is masked to white before
Tesseract sees it, so the photo does not disturb OCR. Sensible for OCR. The side effect
is that the masked region is also white in everything the MCP tools return: both
`get_page_image` and `get_block_image` serve the processed pixels.

The consequence is that an agent cannot tell these two things apart:

- a user-hinted photo region, and
- a Tesseract false positive over genuinely blank paper.

Both arrive as a carea holding one `kind: "image"` block with no text, no
`mean_confidence`, no line metrics, and white pixels at every zoom level.

In this run the agent inspected page 11's `carea_4` at full resolution (a 1160x1098 crop)
and at 2000 px page scale, found white in both, and concluded there was no photo on the
page. That conclusion was wrong. The reasoning was sound given the inputs, which is
exactly the problem: no amount of looking harder resolves it.

It also sent the agent down a side path. Two circumstantial signals were read as evidence
of a scanning artifact when they were nothing of the kind:

- the box extended past the crop rectangle (see section 5), and
- the block carried no confidence or metric values.

### Suggested fix

Cheapest first, and masking does not need to change:

1. **Mark hinted careas in `get_page`.** Either a flag on the carea or a distinct block
   kind such as `hinted_image`. The decision then becomes mechanical: a hinted image
   inside a column merges into it; an unflagged empty image block is a suspected
   artifact, so stop and ask. No image inspection needed at all for the common case.
2. **Optionally serve pre-mask pixels** for those careas from `get_block_image`. Nothing
   is OCR'd there, so there is no reason to hand back the mask. Useful when the agent
   needs to judge whether a photo spans the gutter or carries a caption.

Point 1 alone removes the failure. Point 2 makes picture-level judgement possible.

## 2. Layout descriptions are the agent's only input

`get_project` returns each layout with the user's prose description, and the agent matches
careas against that prose. Thin descriptions cost real time in this run.

Started as:

- `col1` - "Column 1 is the left column of 2. There are no margin columns."
- `col2` - "Column 2 is the right column of 2. There are no margin columns."
- `pagewide` - "Some captions and text boxes span both columns. I call them pagewide."

Good enough for body text, and the agent assigned the plain two-column pages without
hesitation. They did not cover three recurring cases, each of which needed a round trip:

- **Chapter titles.** "Scenen" on page 11 sits top-left above both columns, with a 5.4x
  leading gap before the body. It is not inside the left column, and it does not span
  both columns, so it matched neither description. The agent stopped and asked rather
  than guessing. Answer: chapter titles are always pagewide.
- **Subheaders.** "Geografi" (page 12) and "Nomader og grækere" (page 15) sit inside a
  single column. They belong to that column and should be merged into it.
- **Images.** An image inside one column merges into that column; an image crossing the
  gutter stays pagewide.

Now reads:

- `col1` / `col2` - "Column N is the left/right column of 2. There are no margin columns.
  Subheaders seems to belong to a specific column in this book. Chapter headers belong to
  a pagewide layout."
- `pagewide` - "Some captions and text boxes span both columns. I call them pagewide.
  Chapter headers are always pagewide, but subsections seems to be inside a column in this
  book. Images inside one column merge into it; images crossing the gutter stay pagewide."

**Takeaway for the product:** the rules a book follows are editorial, not geometric, and
the agent has no way to infer them from one page. Prompting the user to write these three
cases into the descriptions up front - titles, subheaders, images - would remove most of
the back-and-forth. A short checklist in the Overview editor would do it.

## 3. Merge irreversibility shapes the whole workflow

A merge is undone only by restoring the whole page from its OCR output. The agent
therefore announced every merge before making it, and declined to merge in three
situations where a mistake would have been expensive:

- page 11's suspected-artifact image (correctly cautious, wrong premise - see section 1),
- text-plus-image groups before the image rule existed,
- anything whose bbox would have swallowed area outside the crop.

This is the right instinct but it costs a round trip each time. Worth considering:

- **A dry run.** `assign_layouts` accepting a preview flag that reports the resulting
  carea bboxes and ids without writing. The agent could then show the user the merged
  geometry and get one confirmation for a whole page.
- **An undo for merges**, even a coarse one. The present fallback - restore the page from
  OCR and lose all hand work on it - is heavy enough that it discourages merging at all.

## 4. Document order and contiguity

On the first pass, page 15's merges were refused: both clusters were non-contiguous
because the right-column image sat between the left column's careas in document order.
`carea_clusters` reported this precisely, with `contiguous: false` and `between:
["carea_5"]`, which was enough to tell the user exactly what to fix. They corrected the
document order, and both merges then went through unchanged.

**This worked well and should be kept as is.** The `between` field naming the offending
carea is what made the problem actionable rather than a bare refusal.

The same goes for the rest of `carea_clusters`. Gaps expressed in multiples of body
leading, plus `left_delta` / `right_delta`, made merge decisions close to mechanical:

- page 13's right column: gaps of 0.2x and 0.19x with aligned edges - obviously one column
  cut in three,
- page 12's right column: gaps of 1.7x and 0.86x, left edges within 7 px, right edge
  differing only because the subheader line is short - again one column,
- page 11's title vs body: 5.4x gap and a 502 px right-edge difference - plainly not one
  column.

Separating `kind: "band"` from `kind: "column"` also did its job: page 13's full-width
image band was identified as pagewide without any image inspection.

## 5. Crop overflow

Several careas extend past the crop rectangle, which is worth a look:

- page 11, the photo: crop ends at x=2061, y=2643; the hint box runs to x=2121, y=2722
  (60 px right, 79 px below),
- page 13: text runs to y=2744 against a crop bottom of 2644,
- page 15: text runs to y=2727 against a crop bottom of 2627.

Roughly 100 px of text below the crop on two pages suggests the crops are slightly tight
rather than that the content bleeds. Unresolved: whether this matters downstream. If the
crop is ever used to clip content rather than just to bound OCR, these pages lose their
last line or two.

Note also that `get_page_image` returned the **full scan** rather than the cropped page,
while the tool description says the crop is applied. Either the description or the
behaviour is wrong. Minor, but it misled the agent when judging whether a carea sat inside
the printed page.

## 6. What needed no change

- `assign_layouts` defaulting to `reassign: false` is right. Across four runs on five
  pages it never once threatened hand-assigned work, and the `skipped` list makes the
  default visible.
- The `unassigned_carea_ids` list plus the "page is not finished" warning is a good
  completion signal. The agent used it deliberately to leave page 11 flagged as
  incomplete while a question was outstanding.
- `set_focus` per page worked as intended for following along.
- Printed-name to stem mapping via `list_pages` was necessary: pages 11-15 are stems
  `side-011` to `side-015`, but earlier pages are `side-00Nb` and front matter is
  `prolog-N`, so no offset rule would have worked.

## Priority

1. Flag hinted image careas in `get_page` (section 1). Blocks correct image handling.
2. Prompt for titles / subheaders / images in layout descriptions (section 2). Removes
   most round trips.
3. Dry-run or undo for merges (section 3). Reduces caution-driven round trips.
4. Resolve crop overflow and the `get_page_image` crop discrepancy (section 5).
