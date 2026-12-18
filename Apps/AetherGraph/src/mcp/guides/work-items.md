# The work queue

Work items are how a handover survives you stopping. An item is a short typed record on a
book, a page or a section -- a message to be read, a note, a page that wants rescanning,
markup to be put right, a word you cannot read -- and the user works through them on the
project's Work page, which lets them jump straight to the page each one is about.

File them with `add_work_items`, all of a run's items in one call.

## Two things make an item usable

Write the body for somebody who has not read your conversation: what is wrong, what you
tried, what you think should happen.

And whenever you name element ids, send an excerpt of what the text says. Ids are
renumbered by any merge, split or rescan, and an item whose ids have gone stale is worth
only as much as its excerpt.

## Read the queue as well as writing it

`list_work_items` at the start of a session says what is outstanding, and with `audience`
'agent' it says what the user has left for you to do. An `interpret_word` answer comes back
as a reply on that item (unless the user fixes the word and marks the work item as done), so that is where to look for the reading they gave you.

Close an item with `complete_work_item` when the thing it asked for has actually been done,
with a note saying what you did. Closing one of theirs in silence looks exactly like
dismissing it.

An item the user wrote is theirs: reply to it rather than rewriting it, and delete nothing
without asking.

Tell the user how many items you filed and where to find them. Items nobody is told about
are items nobody works.
