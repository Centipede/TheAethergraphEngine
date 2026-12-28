# Hinting a page

A hint is a rectangle on the scan with a decision attached, and it is read by the
recogniser rather than by anything downstream. The user draws them on the Hint screen,
before a page is recognised; `add_hints` and `remove_hints` do the same thing in bulk.

## The five kinds

`dropcap` -- a decorated initial opening a paragraph. The region is whited out and the
letter you pass is put back as the first character of the paragraph's first word, so a
dropcap hint with the wrong letter misspells the word. Read it off the scan.

`image` -- a picture, diagram or plate. It comes back as an `image` block with no text,
which holds its place in the page.

`callout` -- a boxed note, pull quote or sidebar the user has decided not to transcribe.
Its text is then genuinely absent from the book. Only mark one when the user has said that
this material is out of scope.

`garbage` -- scanning dirt, a stray mark, a library stamp, a fingertip, bleed-through from
the facing page. Nothing to recover.

`box` -- a region recognised **separately**, as a page in its own right, and merged back
into the page's careas. This is the one kind that adds rather than removes. It is the fix
for a page where the recogniser has run a line from a column straight through an info box
and joined text that belongs to two different content areas -- a line with words that
clearly come from two places is the symptom. The region is whited out of the page around
it, so the page's own lines stop at its edge, and what comes back is ordinary content.

Nothing to do with an hOCR block, which is a paragraph-level element of the page. The hint
was called Block until that clash was noticed; old page databases still carry the word, and
`get_page` reports every one of them as `box`.

## Coordinates

`[left, top, right, bottom]` in original scan pixels: the same space `get_page` reports
every carea, block, line and word in. A rectangle you read off a carea can be passed
straight back with no conversion, because cropping whitens the scanning margins rather than
cutting them off and nothing is ever rebased.

The bound is the scan, not the crop. A rectangle in the scanning margin is accepted, which
is deliberate -- that is where `garbage` lives. One that runs past the edge of the scan is
refused.

Images from `get_page_image` and `get_block_image` may be downscaled and say so. Take
geometry from `get_page`, never by measuring an image.

Hints are the reason something visible in the scan can be missing from the hOCR, so read a
page's existing hints before concluding anything is lost. `get_page_image` shows the page as
printed, hinted regions included: to learn what is in one, look at it.

## Send the whole sweep in one call

One call, as many pages as you like. The page database is written once for the batch and
the structure sync runs once after it. A refused entry refuses the whole call and writes
nothing, naming which entry it was, so a refusal is always safe to correct and retry.

## A hint does nothing until the page is recognised

This is the part that is easy to get wrong. Hints are input to the recogniser. On a page
that has already been recognised, adding one changes the page database and leaves the hOCR
exactly as it was -- and removing one does the same. Nothing you can see in `get_page` will
move.

The server cannot run the recogniser: it is a background job the user starts from the
Recognise screen. So finish the job on the queue instead. File a `rescan` work item against
each page you hinted, all of them in one `add_work_items` call, saying which hint you added
and why. The user works them off the Work page, which jumps straight to the page each item
is about.

Say it to the user as well as filing it, and say the cost: **recognising a page that has
been edited discards every hand edit on it.** On a page with `has_edits` true, that is the
user's decision and not yours to assume -- tell them what they would lose and let them weigh
it against the hint. A page with no hOCR yet costs nothing and needs no warning; it will
pick the hint up when it is first recognised.

## Removing

Only remove a hint the user has asked you to remove, or one you added yourself in this run.
The Hint screen is where they mark these by hand, and quietly undoing that is worse than
leaving a hint you disagree with. If you think one is wrong, say so, or file a work item.

Indices are positions counted from 1, not identities. Removing a hint renumbers the ones
after it, and the user may be editing the same page meanwhile. The answer hands back each
touched page's hints renumbered; take the next call's indices from that, or from a fresh
`get_page`, never from a list you read earlier.
