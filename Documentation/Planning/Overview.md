# Overview Screen

**Status December 17th 2026: Not implemented. Stub — written to carry the flow vocabulary that
[Codex.md](Codex.md) depends on, and to be rewritten against the existing reality next week.**

The project overview holds the settings that belong to the book as a whole rather than to any one
page or section. Other screens read from here; nothing here is per-section.


## Functionality

### Flow vocabulary

The set of flow names a book may use, edited as a list. *main*, *footnotes*, *infoboxes*, *further
reading* — whatever that book actually does. One of them is marked **default**.

Two rules, both of which the Codex relies on:

- The Codex's *Add flows* tool offers this list and nothing else. Flow names are never free text,
  so that a flow means the same thing in every chapter of the book.
- The name marked default is the one the *Add flows* tool assigns as a parent's
  `subsection_default_flow`. *main* by convention, but the marking is what counts, not the name — a
  book whose default flow is called *body* must work the same way. The UI calls it the
  *default container*; in code and comments it is the default flow.

Renaming or removing a flow name that sections already use has to be decided before this is built.
Removal at least needs to be refused while any section still uses the name.

### Level scheme

The per-level naming scheme — `path_prefix`, `title_word`, `code_style`, `in_path_coded` — also
belongs on this screen. Specified in [AetherGraph.md](AetherGraph.md) under *Level scheme*; the
editor for it is not written up yet.

One constraint worth capturing before it is: `in_path_coded = false` cannot be offered for every
tier. Dropping a tier whose descendants restart their numbering inside it collapses two sections onto
one coded path, so the toggle has to be unavailable there rather than merely discouraged.


## UI

Uses the same workspace setup as the other screens.
