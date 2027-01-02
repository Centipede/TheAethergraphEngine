# Putting content in the right frames

The recogniser cuts a page into careas, blocks, lines and words. It cuts well and it cuts
wrongly in predictable ways: one paragraph read as two blocks because a line was indented,
two paragraphs read as one because they were not, a line split across two rows, a word on
the row above where it belongs.

`shuffle` is how that is put right. You declare what a container is to hold, and the
engine works out the moves:

    kind: "block"
    arrangement: [{id: "par_1_7", children: ["line_1_3", "line_1_4", "line_1_22"]}]

`line_1_22` is currently `par_1_9`'s, so that sentence also says `par_1_9` is being taken
apart. One call, one write.

## Which tier

`kind` names the frames, not what moves:

- `carea` -- careas are filled, so **blocks** move between them.
- `block` -- blocks are filled, so **lines** move between them.
- `line` -- lines are filled, so **words** move between them.
- `page` -- the page is the frame, so the **careas** themselves go in a new order.

There is no word tier: a word holds nothing. And reordering without regrouping happens one
tier up -- to put a carea's blocks in a different order, shuffle at `carea` and list them
in the order you want.

## Writing an arrangement

An entry is either an id on its own, which is a container left exactly where and as it is,
or an object, which is one being rebuilt:

    ["par_1_1", {id: "par_1_7", children: [...]}, {children: [...]}, "par_1_9"]

An object with no `id` asks for a new container, and the page mints its id from its own
numbering. Never invent one: an id is the handle the structure database, the section
mapping and the user's browser hold an element by.

The order of the list is the reading order. Listing every sibling -- most of them as bare
ids -- is how you reorder and regroup in the same call, and it is worth the few extra
tokens because it leaves nothing to be inferred. Short of that, the rebuilt containers go
in at the first sibling the arrangement reuses, and anything sitting between the containers
you named closes up behind them.

## What it will not do

A shuffle is a permutation. Once an arrangement moves anything out of a container, it must
say where every one of that container's other contents goes -- list them in another entry,
or in that container again. An unaccounted element refuses the whole call and writes
nothing.

That is deliberate, and it is what makes the tool safe to use on a page you cannot see:
content cannot go missing through a shuffle. Nothing inside what moves is altered either,
so this is not the tool for deleting (`remove_items`), for retyping (`change_word_texts`)
or for a heading (`mark_heading`).

One arrangement is one parent's children. Lines move between blocks of the same carea;
blocks move between careas; to get a line out of a carea altogether, move its block at the
`carea` tier, or shuffle twice.

## What it destroys

Content is conserved. Containers are not:

- A container emptied by the arrangement is **dissolved**, and so is one taken apart and
  not named again. Its id is gone from the page and the answer lists it under `dissolved`.
  `keep_empty` is how you say not to: see "Frames held open" below.
- A dissolved carea takes its flow and layout with it; a minted carea has neither, and the
  answer says so when blocks move into one out of a carea that had them.
- A rebuilt block keeps its id, its heading level, its language and any boundary verdict
  the user assigned by hand. Verdicts the analyser derived are cleared, because they were
  read off lines the block no longer has.
- A minted line has no baseline and no x-height: those are measured by the recogniser and
  cannot be derived from the words. Heading typography is read from them.

There is no undo. The only way back is restoring the page from its OCR output, which loses
every other edit on it. So before a shuffle that dissolves anything, say which containers
you mean and why, and let the user answer.

## Frames held open

An empty container is ordinarily a mistake, which is why emptying one dissolves it. Twice
it is not:

- Tesseract emits blocks with a good box and nothing inside them. That box is a real
  measurement of a real region; the lines are what is missing.
- A page being prepared for a rescan wants a frame over each region to be read again, and
  an empty block or carea in the right place is exactly that.

Pass `keep_empty` true and a container the arrangement empties stays on the page, holding
nothing, with the box and the attributes it had. Say which containers you mean to leave
empty and why before you do it: outside those two cases, an emptied container is one the
page has finished with, and a frame nobody rescans is clutter that every later pass has to
read past.

Two things it does not do. It will not mint an empty container -- a new one has no box of
its own and nothing inside to derive one from, so there would be nothing to keep; and it
has no bearing on a container the arrangement takes apart and does not name again, because
something absent from the arrangement is absent from the result. To hold a frame open, name
it with an empty list.

A container holding nothing keeps the box it had whether or not you passed the flag: there
is nothing inside to measure, and an empty frame is only as useful as its position. So a
hollow block moved between careas, or left alone while its neighbours are regrouped, comes
through with its box intact.

## Afterwards

Every id the arrangement consumed is stale, and `moved`, `dissolved` and `minted` in the
answer say which. The answer also reports the parent's whole sequence as it now stands, so
you can check the reading order without another call. Read the page again before the next
pass over it.
