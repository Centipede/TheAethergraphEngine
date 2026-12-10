# PDF Text Extraction on Hayro

**Status December 10th 2026: not implemented. Deferred deliberately, not blocked.**

The importer can take a born-digital PDF's own characters instead of recognising
them, but only through the PDFium backend. See
[Ingestor.md](Ingestor.md#taking-the-pdfs-text-instead-of-recognising-it) for
what the feature does and how a reader reaches it.

This document exists because "Hayro cannot extract text" is the wrong summary,
and we would rather not rediscover that from scratch in six months. Hayro has no
text-extraction API, which is true and is where the sentence usually stops. But
it hands a `Device` implementation enough per-glyph information to reconstruct
one, and the reconstruction is mostly tractable. The work is worth doing when
there is appetite for it; it was not worth doing in the same change that
introduced the renderer.

All line references are to the versions in use: `hayro` and `hayro-interpret`
0.10.0, `hayro-font` 0.6.0, `hayro-cmap` 0.1.2. Upstream calls the API "still
settling", so expect drift.

## What has to be reconstructed

PDF has no notion of a word, a line, a paragraph or a column. Nothing in the
file says "paragraph"; there are only glyphs with positions. So extraction is
really two jobs, and we already do the second one ourselves:

1. **Harvest** — get every glyph on the page with its text, its position and its
   size. `src/pdf/pdfium.rs::chars_from_page` does this for PDFium, producing a
   `Vec<PdfChar>`.
2. **Group** — rebuild words, lines, paragraphs and columns from that geometry.
   `src/pdf/hocr.rs` does this, and it is backend-agnostic: it takes
   `&[PdfChar]` and knows nothing about where they came from.

Only step 1 is missing on Hayro. Step 2 is some five hundred lines of grouping
logic we would reuse untouched. Note what that implies: **PDFium's own word and
text-segment APIs are not used and never were.** "Hayro has no word API" is
therefore not the gap, because we would throw a word API away if we had one.

## The contract to fill: `PdfChar`

`src/pdf/mod.rs:203` defines what step 2 needs per character:

| Field | Meaning | Source on PDFium |
|---|---|---|
| `ch` | one `char` | `unicode_char()` |
| `bbox` | `[left, top, right, bottom]` in scan pixels | `loose_bounds()` |
| `origin_x`, `origin_y` | baseline origin in scan pixels | `origin()` |
| `font_px` | font size in scan pixels | `scaled_font_size()` |
| `generated` | synthesised by the renderer, never emitted | `is_generated()` |
| `invisible` | drawn in an invisible render mode | `render_mode()` |

Characters rotated more than a degree are dropped outright
(`pdfium.rs:227`) rather than laid out badly.

### Which of those actually carry weight

This matters for judging the risk, so it is worth being precise. Every tuning
constant in `hocr.rs` scales one of these quantities:

- `DROPCAP_RATIO` (`:227`), `GUTTER_BODY_RATIO` (`:291`),
  `BASELINE_TOLERANCE` (`:358`), `INDENT_RATIO` (`:424`) — all scale
  `font_px`, via the median body size from `body_font` (`:207`).
- `BLOCK_GAP_RATIO` (`:424`) — scales measured baseline advance, i.e.
  `origin_y`.
- `WORD_GAP_RATIO` (`:453`) — the only constant that touches `bbox`, and only
  its horizontal edges, and only between two inked characters: whitespace
  resets the comparison at `:447`, so a space's own box is never measured.

So `font_px`, `origin_x` and `origin_y` are load-bearing. The **vertical**
extent of `bbox` is used for exactly two things: `union()` (`:508`), which
produces the emitted hOCR word, line and block extents, and `centre()`
(`mod.rs:221`), which decides whether a character falls inside the crop or
under a hint.

## What Hayro offers

We already drive `interpret_page` with a custom `Device` — `TextProbe` in
`src/pdf/hayro.rs` detects which kind of text layer a page carries. That is the
same mechanism a harvester would use; the beachhead exists.

The callback is `hayro-interpret/src/device.rs:31`:

```rust
fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode)
```

A "run" is **one show-text operator**, not a word and not a line.
`interpret/mod.rs:524-536` collapses a whole `TJ` array — kerning numbers
included — into a single run; `Tj` yields one run per string. A run is therefore
whatever chunk the producing application happened to emit: often a line,
sometimes a fragment, occasionally one glyph.

Per glyph (`hayro-font/src/lib.rs:313-380`, `hayro-interpret/src/font/mod.rs`):

- `as_unicode() -> Option<BfString>` — the text.
- `transform() -> Affine` — placement in text space.
- `outline() -> BezPath` — the glyph outline at 1000 units per em.
  `hinted_outline(ppem, cache)` is also available.
- `advance_width() -> Option<f32>`.
- `char_code()`, `glyph_id()`, `identifier()`, `font_data()` — the last returns
  raw font bytes plus PostScript name and weight/italic/serif/monospace flags.

Per run: `writing_mode()`, and the `DrawMode`, which is `Invisible` for an OCR
layer. Invisible text does reach the device — `interpret/text.rs:111` says so in
as many words: *"Invisible text still reaches the device, e.g. for text
extraction."* That is what makes the existing `TextProbe` possible.

### Geometry is more available than it looks

Two findings do most of the work:

**Page coordinates.** `glyph.transform()` is text-space, but `DrawProps` carries
the CTM as a public field (`types.rs:239-248`), and composing the two gives
device space. This is not guesswork — it is exactly what Hayro's own renderer
does at `hayro/src/glyph.rs:225`:

```rust
props.transform * glyph.transform()
```

**Advances come free, kerning included.** `apply_code_advance`
(`interpret/state.rs:176-201`) folds character spacing, word spacing and
horizontal scaling into the text matrix, and `TJ`'s adjustments go there too.
So the delta between two consecutive glyph origins *is* the true advance, with
all spacing and kerning already applied. For glyph *i*, the horizontal box is
`origin(i)` to `origin(i+1)`, and only the last glyph in a run needs
`advance_width()`. That sidesteps `Tz`, `Tc` and `Tw` entirely — and it is a
better signal for word-gap detection than an ink edge would be.

## The three real problems

### 1. Ink bounds versus metric bounds — resolved, not a problem

PDFium's `loose_bounds` is a font-metrics box: ascent to descent, full advance
width, whether or not there is ink in it. Hayro's `outline()` gives the ink box.
Hayro exposes no vertical font metrics at all — `OutlineFontData`
(`hayro-font/src/outline.rs:11`) carries raw bytes and naming flags but no
ascent or descent, so metric boxes would mean parsing the font with `skrifa`
(already in the dependency tree) or approximating from the font size.

**We should not bother.** Tesseract's hOCR bounding boxes are ink bounds too.
Every consumer downstream of `hocr.rs` — the Folios overlay, the structure
database, the MCP layout tools — has only ever been fed ink bounds for scanned
pages, and the two places the vertical extent is used are precisely the two that
already see Tesseract's. Emitting ink bounds on the Hayro path makes it *more*
consistent with the OCR path, not less.

One consequence to keep in mind: the hOCR baseline is recorded as an offset from
the box bottom (`hocr.rs:501`), so with ink bounds the offset becomes zero on a
line with no descenders. That is also what Tesseract produces, so it is correct
behaviour rather than a defect — but it is a real difference from the PDFium
path's output for the same page, and any test that diffs the two must expect it.

### 2. Composed characters — the serious one

`as_unicode()` returns `BfString::Char(char)` or `BfString::String(String)`
(`hayro-cmap/src/lib.rs:628`). One glyph can map to several characters: `ffi` is
one glyph in many serif fonts, and a `ToUnicode` CMap may map a single code to
an arbitrary string.

`PdfChar.ch` is a single `char` with a single box. PDFium resolves this itself
and hands back one character per box. On Hayro we would have to divide one
glyph's advance across *n* characters, and there is no honest way to do it —
the sub-advances are not in the file. Candidate approaches, none free:

- Split the advance evenly. Wrong, but wrong by less than a glyph's width, and
  word grouping would still land correctly because the gap test only looks at
  the first and last character of a cluster in practice.
- Widen `PdfChar` to carry `SmallVec<char>` or a `String`, and teach `hocr.rs`
  that a character may be a cluster. Correct, and the invasive option: `ch` is
  touched throughout `hocr.rs` and in its tests.
- Emit the cluster as one `PdfChar` whose `ch` is the first character and keep
  the rest in a new field consulted only when the word text is assembled at
  `hocr.rs:465`. Cheap, nearly correct, slightly dishonest.

This is unresolved and is the main reason the work is not a weekend's
afternoon.

### 3. `font_px`

PDFium hands over `scaled_font_size`. On Hayro the font size is inside the
composed `Affine` — `temp_transform` (`interpret/state.rs:135`) builds it from
`font_size`, horizontal scaling and rise, and the text and page matrices sit on
top. Recovering a scalar means taking the transform's vertical scale factor,
which is well defined for the ordinary case but needs thought under non-uniform
scaling, skew and rotation. Since four tuning constants key off `font_px`,
getting this wrong degrades dropcap detection and column splitting quietly —
which is the failure mode worth fearing, and the one that argued for refusing
rather than approximating in the first place.

A fourth, smaller item: **Type 3 fonts**. `Glyph::Type3` offers `as_unicode()`,
`char_code()` and `advance_width()` but no `outline()` — a Type 3 glyph is a
procedure, not a contour. Boxes for those would have to come from the advance
and the font matrix alone. Some older OCR producers emit Type 3 fonts, so this
is not purely theoretical.

## Amortising it

Nothing here needs to land at once, and each stage is independently useful.

1. **Harvest with ink boxes and pretend clusters do not exist.** Implement
   `render::page_chars` using origin deltas for horizontal extent, `outline()`
   bounds for vertical, and `BfString::Char` only — skip glyphs that map to a
   string. Measure how many glyphs that skips across the fixture set and a real
   book. If it is a fraction of a percent outside ligature-heavy typesetting,
   the rest can wait a long time.
2. **Settle `font_px`.** Decompose the transform, and test against the PDFium
   path on the existing fixtures, which already carry known font sizes.
3. **Decide the cluster representation** on the evidence from stage 1, then
   implement it.
4. **Type 3** glyphs, if a real document ever demands them.

Each stage can ship behind the capability flag that already exists:
`PdfRenderBackend::can_extract_text` (`src/pdf/mod.rs`) is what every gate in
the UI and the handlers keys off, so flipping Hayro's answer to `true` is the
only switch to throw.

## What would have to be proved

The fixtures in `Apps/AetherGraph/test/fixtures/` are the test bed, and
`dropcap-twocol.pdf` is the one that matters: it exercises dropcap detection and
gutter splitting, the two things a bad `font_px` ruins.

The test to write is not "does Hayro produce hOCR" but **"does Hayro's hOCR
group the same way PDFium's does"** — same word count per line, same line count
per block, same block count per column, same column count per page, and the same
dropcap found. Box coordinates should *not* be asserted equal, for the ink
versus metric reason above; compare centres within a tolerance instead.

A cross-backend agreement test already exists for page count and pixel
dimensions and self-skips without the PDFium library
(`pdfium.rs::library_or_skip`). The grouping comparison belongs beside it, under
the same guard.

## Decision record

**December 10th 2026.** Hayro shipped as the default renderer with text
extraction unimplemented, both entry points disabled and saying why. The
alternative was a best-effort harvester feeding geometry that `hocr.rs` was not
tuned for, which produces plausible-looking but subtly mis-grouped hOCR — worse
than an honest refusal, because nobody checks structure they were not warned
about. Reviewing the API afterwards showed the refusal was over-stated: the
blocker is composed characters and `font_px` recovery, not the absence of
geometry, and the ink-bounds objection dissolves once you notice Tesseract has
been giving us ink bounds all along.
