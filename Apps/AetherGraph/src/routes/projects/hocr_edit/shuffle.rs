//! Regrouping a container's children by declaring the result.
//!
//! The UI moves one element at a time, up or down, because a hand on a mouse works that
//! way: you see the page, you nudge a line, you look again. An agent does not. Copying
//! that idiom would cost it one call per nudge, each one against a page whose ids it has
//! to re-read, and nothing in the sequence would say what the sequence was for.
//!
//! So this is the other idiom: the caller declares what the container should hold, and
//! the engine works out the moves. `par_1_7` holds `line_1_3`, `line_1_4`, `line_1_22` --
//! and because `line_1_22` is currently `par_1_9`'s, that sentence also says `par_1_9` is
//! being taken apart. One call, one write, and the call itself reads as the intent.
//!
//! # What a shuffle is not
//!
//! It moves content between frames and changes nothing inside it. A word keeps its text,
//! its confidence and its box; a line keeps its words. Deleting is [`super::remove_items`]
//! and retyping is [`super::change_word_texts`]: an operation that could do either by
//! accident is one an agent cannot be trusted with, so the engine refuses anything that is
//! not a permutation of the children it was handed. Content is conserved. *Containers are
//! not* -- emptying one is how you dissolve it, and that is the one thing here that
//! destroys anything.

use super::{resolve_item, ItemKind};
use crate::hocr_parser::{
    Evidence, HocrBlock, HocrBlockHints, HocrBlockKind, HocrCarea, HocrLine, HocrPage,
};
use std::collections::HashMap;

/// Which tier of container an arrangement rebuilds.
///
/// Named for the container and not for what moves, because the container is what the
/// caller writes down: `block` means blocks are the frames being filled, and so it is
/// lines that move. That makes the page a tier of its own -- it is the frame the careas
/// sit in -- and leaves no tier for words, which hold nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    Page,
    Carea,
    Block,
    Line,
}

impl ContainerKind {
    /// Every tier, outermost first.
    pub const ALL: [ContainerKind; 4] = [
        ContainerKind::Page,
        ContainerKind::Carea,
        ContainerKind::Block,
        ContainerKind::Line,
    ];

    /// The word a caller names it by.
    pub fn as_str(self) -> &'static str {
        match self {
            ContainerKind::Page => "page",
            ContainerKind::Carea => "carea",
            ContainerKind::Block => "block",
            ContainerKind::Line => "line",
        }
    }

    /// Read a tier from the word a caller sent, or `None` if it is not one of them.
    pub fn parse(name: &str) -> Option<ContainerKind> {
        ContainerKind::ALL.into_iter().find(|k| k.as_str() == name)
    }

    /// The tier that moves at this tier: what the containers hold.
    pub fn child_kind(self) -> ItemKind {
        match self {
            ContainerKind::Page => ItemKind::Carea,
            ContainerKind::Carea => ItemKind::Block,
            ContainerKind::Block => ItemKind::Line,
            ContainerKind::Line => ItemKind::Word,
        }
    }

    /// The plural of what the containers hold, for a message about a whole list.
    pub fn children(self) -> &'static str {
        self.child_kind().plural()
    }

    /// What the containers sit in, for a message about the single-parent rule.
    fn parent_word(self) -> &'static str {
        match self {
            ContainerKind::Page => "page",
            ContainerKind::Carea => "page",
            ContainerKind::Block => "carea",
            ContainerKind::Line => "block",
        }
    }
}

/// One entry of an arrangement: a container as it is to end up.
///
/// Deliberately without serde or schemars derives, like [`super::WordTextChange`]: the
/// MCP argument type is an untagged enum so that an untouched sibling can be written as a
/// bare id, and that shape belongs at the edge rather than in the engine.
#[derive(Debug, Clone)]
pub struct Entry {
    /// An existing container whose id -- and whose assigned attributes -- this entry
    /// keeps, or `None` to have a new one minted.
    pub id: Option<String>,
    /// What the container is to hold, in order. `None` leaves an existing container
    /// exactly as it is: it is named only to say where it sits.
    pub children: Option<Vec<String>>,
}

/// One container as the shuffle left it.
#[derive(Debug)]
pub struct ShuffledContainer {
    pub id: String,
    /// What it holds now, in order.
    pub children: Vec<String>,
    /// Its box, recomputed from what it holds -- except an image block, whose box was
    /// drawn rather than derived and is left alone.
    pub bbox: [i32; 4],
    /// True if this container did not exist before the call.
    pub minted: bool,
}

/// What a shuffle did to the page.
#[derive(Debug)]
pub struct Shuffle {
    /// The tier that was rebuilt.
    pub kind: ContainerKind,
    /// The parent's children as they now stand, in reading order: the rebuilt containers
    /// and the untouched ones together, because the caller's next decision is about the
    /// whole sequence and not only the part it wrote.
    pub containers: Vec<ShuffledContainer>,
    /// Containers that no longer exist: emptied by the arrangement, or taken apart by it
    /// and not named again.
    pub dissolved: Vec<String>,
    /// Ids minted for containers the arrangement asked for without naming.
    pub minted: Vec<String>,
    /// Children that ended up in a different container from the one they were in.
    pub moved: Vec<String>,
    /// Anything that happened which the caller did not ask for and should be told.
    pub warnings: Vec<String>,
    /// False when the arrangement describes the page as it already was.
    pub changed: bool,
}

/// One container of the tier being rebuilt, by id, as the page currently has it.
struct Facts {
    id: String,
    /// The container it sits in. Empty for a carea, which sits in the page.
    parent: String,
    /// What it holds, in order.
    children: Vec<String>,
}

/// Every container of `kind`, with its parent and its children, in document order.
///
/// One read of the tree answers every question the planner asks of it -- where an id is,
/// what it holds, whose child it is, and what changed by the end -- so the planner works
/// on ids throughout and indexes nothing.
fn facts(page: &HocrPage, kind: ContainerKind) -> Vec<Facts> {
    let mut out = Vec::new();
    for carea in &page.careas {
        match kind {
            ContainerKind::Page => {}
            ContainerKind::Carea => out.push(Facts {
                id: carea.id.clone(),
                parent: String::new(),
                children: carea.blocks.iter().map(|b| b.id.clone()).collect(),
            }),
            ContainerKind::Block => {
                for block in &carea.blocks {
                    out.push(Facts {
                        id: block.id.clone(),
                        parent: carea.id.clone(),
                        children: block.lines.iter().map(|l| l.id.clone()).collect(),
                    });
                }
            }
            ContainerKind::Line => {
                for block in &carea.blocks {
                    for line in &block.lines {
                        out.push(Facts {
                            id: line.id.clone(),
                            parent: block.id.clone(),
                            children: line.words.iter().map(|w| w.id.clone()).collect(),
                        });
                    }
                }
            }
        }
    }
    out
}

/// A container as the plan has it: the final list is the parent's whole new child list,
/// untouched siblings included, so applying it is the same work whatever the caller wrote.
struct Planned {
    id: String,
    /// The existing container to take attributes from, or `None` for a minted one.
    source: Option<String>,
    children: Vec<String>,
}

/// Regroup one tier of a page by declaring what its containers are to hold.
///
/// Every id is checked, and the whole arrangement is planned, before the page is touched:
/// a refused call leaves the page exactly as it was, which is what makes a refusal safe to
/// read, correct and retry. Like a removal, a shuffle cannot be undone -- the only way
/// back is restoring the page from its OCR output, which loses every other edit on it.
///
/// `keep_empty` turns off the one thing here that destroys anything: a container the
/// arrangement empties stays on the page, holding nothing, with the box and the
/// attributes it had. See [`shuffle`]'s caller-facing note in the `shuffling` guide topic
/// for when that is what you want -- it is a page being prepared for a rescan, where an
/// empty frame in the right place is the whole point.
pub fn shuffle(
    page: &mut HocrPage,
    kind: ContainerKind,
    entries: &[Entry],
    keep_empty: bool,
) -> Result<Shuffle, String> {
    if entries.is_empty() {
        return Err(format!(
            "An empty arrangement says nothing. List the {} as they are to end up.",
            kind.as_str()
        ));
    }

    if kind == ContainerKind::Page {
        return shuffle_page(page, entries);
    }

    let before = facts(page, kind);
    let (parent, plan) = plan(page, kind, entries, &before, keep_empty)?;

    // Everything below this line is bookkeeping and mutation; nothing else can refuse.
    let dissolved: Vec<String> = before
        .iter()
        .filter(|f| f.parent == parent && !plan.iter().any(|p| p.source.as_deref() == Some(&f.id)))
        .map(|f| f.id.clone())
        .collect();
    let minted: Vec<String> = plan
        .iter()
        .filter(|p| p.source.is_none())
        .map(|p| p.id.clone())
        .collect();

    let warnings = warn_about(page, kind, &plan, &before, &dissolved);

    match kind {
        ContainerKind::Carea => rebuild_careas(page, &plan),
        ContainerKind::Block => rebuild_blocks(page, &parent, &plan),
        ContainerKind::Line => rebuild_lines(page, &parent, &plan),
        ContainerKind::Page => unreachable!("handled above"),
    }

    let after = facts(page, kind);
    let moved = moved_children(&before, &after);
    let changed = before
        .iter()
        .map(|f| (&f.id, &f.children))
        .ne(after.iter().map(|f| (&f.id, &f.children)));

    Ok(Shuffle {
        kind,
        containers: after
            .iter()
            .filter(|f| f.parent == parent)
            .map(|f| ShuffledContainer {
                id: f.id.clone(),
                children: f.children.clone(),
                bbox: bbox_of(page, &f.id),
                minted: minted.contains(&f.id),
            })
            .collect(),
        dissolved,
        minted,
        moved,
        warnings,
        changed,
    })
}

/// Reorder a page's careas, which is all an arrangement at the page's own tier can mean.
///
/// The page is the one container with no siblings and nothing above it, so there is
/// nothing to mint, nothing to dissolve and no insertion point for a partial list to key
/// on: the arrangement is the careas in their new order and has to name them all.
fn shuffle_page(page: &mut HocrPage, entries: &[Entry]) -> Result<Shuffle, String> {
    let mut wanted: Vec<String> = Vec::new();
    for entry in entries {
        if entry.children.is_some() {
            return Err(
                "At kind 'page' an arrangement is carea ids in their new order, nothing \
                 more -- a page holds careas and that is all there is to say about it. To \
                 move blocks between careas, shuffle at kind 'carea' instead."
                    .to_string(),
            );
        }
        let Some(id) = &entry.id else {
            return Err(
                "An arrangement at kind 'page' cannot mint a carea: every entry must name \
                 one that is already on the page. A carea is added by drawing it on the \
                 page, not by reordering."
                    .to_string(),
            );
        };
        resolve_item(page, ItemKind::Carea, id)
            .map_err(|e| format!("{e} Nothing was moved."))?;
        if wanted.contains(id) {
            return Err(format!(
                "'{id}' is listed twice. A carea sits in one place, so name each one once."
            ));
        }
        wanted.push(id.clone());
    }

    let current: Vec<String> = page.careas.iter().map(|c| c.id.clone()).collect();
    let missing: Vec<&String> = current.iter().filter(|id| !wanted.contains(id)).collect();
    if !missing.is_empty() {
        return Err(format!(
            "A page's careas are reordered all at once, so the arrangement has to name \
             every one of them. Missing: {}. Nothing was moved.",
            missing
                .iter()
                .map(|id| id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    let changed = current != wanted;
    if changed {
        let mut by_id: HashMap<String, HocrCarea> = page
            .careas
            .drain(..)
            .map(|c| (c.id.clone(), c))
            .collect();
        page.careas = wanted
            .iter()
            .filter_map(|id| by_id.remove(id))
            .collect();
    }

    Ok(Shuffle {
        kind: ContainerKind::Page,
        containers: page
            .careas
            .iter()
            .map(|c| ShuffledContainer {
                id: c.id.clone(),
                children: c.blocks.iter().map(|b| b.id.clone()).collect(),
                bbox: c.bbox.0,
                minted: false,
            })
            .collect(),
        dissolved: vec![],
        minted: vec![],
        moved: vec![],
        warnings: if changed {
            vec![
                "The careas are in a new order, so the page's reading order has changed. \
                 Nothing else about it did -- no carea was taken apart and no block moved \
                 between careas."
                    .to_string(),
            ]
        } else {
            vec![]
        },
        changed,
    })
}

/// Turn an arrangement into the parent's whole new child list, or refuse it.
///
/// Every refusal in a shuffle is raised here, before anything is mutated.
fn plan(
    page: &HocrPage,
    kind: ContainerKind,
    entries: &[Entry],
    before: &[Facts],
    keep_empty: bool,
) -> Result<(String, Vec<Planned>), String> {
    let find = |id: &str| before.iter().find(|f| f.id == id);

    // ── The entries themselves ────────────────────────────────────────────────
    let mut named: Vec<String> = Vec::new();
    for entry in entries {
        match (&entry.id, &entry.children) {
            (None, None) => {
                return Err(format!(
                    "An entry with neither an id nor {} does nothing. Name a {} to leave \
                     it where it is, or list the {} a new one is to hold.",
                    kind.children(),
                    kind.as_str(),
                    kind.children()
                ))
            }
            (None, Some(children)) if children.is_empty() => {
                return Err(format!(
                    "An entry with no id and an empty list would mint a {} holding no {}, \
                     which is not a thing a page can hold -- a minted container has no box \
                     of its own, and an empty one would have nothing to derive one from \
                     either. An empty list names an existing {} to empty, so it needs that \
                     {}'s id, and keep_empty if the frame is to stay.",
                    kind.as_str(),
                    kind.children(),
                    kind.as_str(),
                    kind.as_str()
                ))
            }
            _ => {}
        }

        if let Some(id) = &entry.id {
            resolve_item(page, item_kind_of(kind), id).map_err(|e| {
                format!(
                    "{e} Nothing was moved. An arrangement reuses ids that are already on \
                     the page; leave the id out and a new {} is minted for you.",
                    kind.as_str()
                )
            })?;
            if named.contains(id) {
                return Err(format!(
                    "'{id}' is listed twice. A {} sits in one place and holds one list, so \
                     name it once with everything it is to hold.",
                    kind.as_str()
                ));
            }
            named.push(id.clone());
        }
    }

    // An image block holds no lines and its box was drawn rather than measured, so filling
    // it with lines or emptying it are both nonsense -- and emptying it would take the
    // image off the page, which is remove_items' job and not a shuffle's.
    if kind == ContainerKind::Block {
        for entry in entries {
            let (Some(id), Some(_)) = (&entry.id, &entry.children) else {
                continue;
            };
            if block_kind(page, id) == Some(HocrBlockKind::Image) {
                return Err(format!(
                    "'{id}' is an image block: it holds no lines, and its box was drawn \
                     rather than measured from them. Leave it out of the arrangement, or \
                     name it on its own as a block to keep where it is. Nothing was moved."
                ));
            }
        }
    }

    // ── The children, and the containers they come out of ─────────────────────
    let mut child_of: HashMap<String, String> = HashMap::new();
    for f in before {
        for child in &f.children {
            child_of.insert(child.clone(), f.id.clone());
        }
    }

    let mut claimed: Vec<String> = Vec::new();
    let mut opened: Vec<String> = Vec::new();
    for entry in entries {
        let Some(children) = &entry.children else {
            continue;
        };
        // A container named with a list is opened by that alone, even an empty one: that
        // is how a caller says "this one ends up holding nothing", and the permutation
        // check below is what then insists its old contents went somewhere.
        if let Some(id) = &entry.id {
            if !opened.contains(id) {
                opened.push(id.clone());
            }
        }
        for child in children {
            resolve_item(page, kind.child_kind(), child)
                .map_err(|e| format!("{e} Nothing was moved."))?;
            if claimed.contains(child) {
                return Err(format!(
                    "'{child}' is listed twice. Each of the {} goes in exactly one {}.",
                    kind.children(),
                    kind.as_str()
                ));
            }
            claimed.push(child.clone());
            if let Some(from) = child_of.get(child) {
                if !opened.contains(from) {
                    opened.push(from.clone());
                }
            }
        }
    }

    if opened.is_empty() {
        return Err(format!(
            "Nothing in this arrangement moves: every entry names a {} and leaves it \
             alone. Give at least one of them the {} it is to hold -- or, if putting the \
             {} themselves in a new order is the whole of what you want, shuffle at kind \
             '{}', where they are the content rather than the frames.",
            kind.as_str(),
            kind.children(),
            item_kind_of(kind).plural(),
            kind.parent_word()
        ));
    }

    // ── One parent ────────────────────────────────────────────────────────────
    //
    // An arrangement is a parent's children in their new order, so a list spanning two
    // parents has no single order to be in. Saying so is better than inventing one: the
    // coarser tier is where content crosses that boundary.
    let mut parents: Vec<(&str, &str)> = Vec::new();
    for id in named.iter().chain(opened.iter()) {
        if let Some(f) = find(id) {
            if !parents.iter().any(|(_, p)| *p == f.parent) {
                parents.push((f.id.as_str(), f.parent.as_str()));
            }
        }
    }
    if parents.len() > 1 {
        let (first_id, first_parent) = parents[0];
        let (other_id, other_parent) = parents[1];
        return Err(format!(
            "'{first_id}' is in {} '{first_parent}' and '{other_id}' is in '{other_parent}', \
             and one arrangement is one {}'s children in their new order. Shuffle each {} \
             in its own call, or move whole {} between {}s with kind '{}'.",
            kind.parent_word(),
            kind.parent_word(),
            kind.parent_word(),
            item_kind_of(kind).plural(),
            kind.parent_word(),
            kind.parent_word()
        ));
    }
    let parent = parents
        .first()
        .map(|(_, p)| p.to_string())
        .unwrap_or_default();

    // ── Contradictions and content that would vanish ──────────────────────────
    for entry in entries {
        if entry.children.is_none() {
            if let Some(id) = &entry.id {
                if opened.contains(id) {
                    return Err(format!(
                        "'{id}' is named as a {} to leave alone, and its {} are moved into \
                         another one in the same call. Say which: list it with everything \
                         it is to hold, or leave its {} where they are.",
                        kind.as_str(),
                        kind.children(),
                        kind.children()
                    ));
                }
            }
        }
    }

    let mut lost: Vec<String> = Vec::new();
    for id in &opened {
        let Some(f) = find(id) else { continue };
        for child in &f.children {
            if !claimed.contains(child) {
                lost.push(format!("{child} (of {id})"));
            }
        }
    }
    if !lost.is_empty() {
        return Err(format!(
            "A shuffle moves {} and never drops them, so once a {} is opened the \
             arrangement has to say where each of its {} goes. Not accounted for: {}. Add \
             them to an entry -- or, if they really are to go, call remove_items first and \
             shuffle afterwards. Nothing was moved.",
            kind.children(),
            kind.as_str(),
            kind.children(),
            lost.join(", ")
        ));
    }

    // ── The result, in order ──────────────────────────────────────────────────
    let mut next_numbers: HashMap<String, usize> = HashMap::new();
    let stem_source = opened
        .first()
        .cloned()
        .or_else(|| before.first().map(|f| f.id.clone()))
        .unwrap_or_default();

    let mut arranged: Vec<Planned> = Vec::new();
    for entry in entries {
        let Some(children) = &entry.children else {
            // Untouched: it keeps what it holds, and the entry only says where it sits.
            let id = entry.id.clone().unwrap_or_default();
            let children = find(&id).map(|f| f.children.clone()).unwrap_or_default();
            arranged.push(Planned {
                id: id.clone(),
                source: Some(id),
                children,
            });
            continue;
        };
        if children.is_empty() && !keep_empty {
            // Emptied, so it is not in the result at all. Its id joins the dissolved.
            continue;
        }
        let id = match &entry.id {
            Some(id) => id.clone(),
            None => page.get_unique_id(&stem_source, &mut next_numbers),
        };
        arranged.push(Planned {
            id,
            source: entry.id.clone(),
            children: children.clone(),
        });
    }

    if arranged.is_empty() {
        return Err(format!(
            "This arrangement empties every {} it names and puts nothing in their place, \
             which would take that whole {} off the page. Use remove_items if that is what \
             you mean.",
            kind.as_str(),
            kind.parent_word()
        ));
    }

    // Siblings the arrangement never mentions stay where they are, and the rebuilt
    // containers go in at the first place the arrangement touches: the earliest sibling
    // whose id it reuses, or failing that the earliest it takes apart.
    let siblings: Vec<&Facts> = before.iter().filter(|f| f.parent == parent).collect();
    let untouched: Vec<&Facts> = siblings
        .iter()
        .filter(|f| !named.contains(&f.id) && !opened.contains(&f.id))
        .copied()
        .collect();

    if untouched.is_empty() {
        return Ok((parent, arranged));
    }

    let anchor = siblings
        .iter()
        .position(|f| arranged.iter().any(|p| p.source.as_deref() == Some(&f.id)))
        .or_else(|| siblings.iter().position(|f| opened.contains(&f.id)))
        .unwrap_or(0);
    let at = siblings[..anchor]
        .iter()
        .filter(|f| untouched.iter().any(|u| u.id == f.id))
        .count();

    let mut out: Vec<Planned> = untouched
        .iter()
        .map(|f| Planned {
            id: f.id.clone(),
            source: Some(f.id.clone()),
            children: f.children.clone(),
        })
        .collect();
    out.splice(at..at, arranged);
    Ok((parent, out))
}

/// The tier an entry's own id is of, which is the tier being rebuilt.
fn item_kind_of(kind: ContainerKind) -> ItemKind {
    match kind {
        ContainerKind::Carea => ItemKind::Carea,
        ContainerKind::Block => ItemKind::Block,
        ContainerKind::Line => ItemKind::Line,
        // The page's own tier is not one an id can name; shuffle_page never asks.
        ContainerKind::Page => ItemKind::Carea,
    }
}

/// A block's kind, if that id is a block on this page.
fn block_kind(page: &HocrPage, id: &str) -> Option<HocrBlockKind> {
    page.careas
        .iter()
        .flat_map(|c| c.blocks.iter())
        .find(|b| b.id == id)
        .map(|b| b.kind)
}

/// A container's box after the rebuild, for the answer.
fn bbox_of(page: &HocrPage, id: &str) -> [i32; 4] {
    for carea in &page.careas {
        if carea.id == id {
            return carea.bbox.0;
        }
        for block in &carea.blocks {
            if block.id == id {
                return block.bbox.0;
            }
            for line in &block.lines {
                if line.id == id {
                    return line.bbox.0;
                }
            }
        }
    }
    [0, 0, 0, 0]
}

/// Children whose container is not the one they were in.
fn moved_children(before: &[Facts], after: &[Facts]) -> Vec<String> {
    let mut was: HashMap<&str, &str> = HashMap::new();
    for f in before {
        for child in &f.children {
            was.insert(child.as_str(), f.id.as_str());
        }
    }
    let mut out = Vec::new();
    for f in after {
        for child in &f.children {
            if was.get(child.as_str()).copied() != Some(f.id.as_str()) {
                out.push(child.clone());
            }
        }
    }
    out
}

/// What the caller did not ask for and should be told.
fn warn_about(
    page: &HocrPage,
    kind: ContainerKind,
    plan: &[Planned],
    before: &[Facts],
    dissolved: &[String],
) -> Vec<String> {
    let mut warnings = Vec::new();

    let kept_empty: Vec<&str> = plan
        .iter()
        .filter(|p| p.children.is_empty())
        .map(|p| p.id.as_str())
        .collect();
    if !kept_empty.is_empty() {
        warnings.push(format!(
            "Holding nothing, and kept anyway: {}. Each is a frame now -- the box it had, \
             with no {} in it -- which is what a rescan needs and nothing else reads. \
             Without keep_empty it would have been dissolved.",
            kept_empty.join(", "),
            kind.children()
        ));
    }

    if !dissolved.is_empty() {
        warnings.push(format!(
            "Gone from the page, emptied by this arrangement: {}. Their {} were moved and \
             not lost, but every id you read before this call may now be stale -- read the \
             page again before the next edit.",
            dissolved.join(", "),
            kind.children()
        ));
    }

    for minted in plan.iter().filter(|p| p.source.is_none()) {
        match kind {
            // A minted carea has no flow and no layout, and the blocks moving into it
            // usually came from one that had both. Nothing else would say so.
            ContainerKind::Carea => {
                let donors: Vec<&Facts> = before
                    .iter()
                    .filter(|f| f.children.iter().any(|c| minted.children.contains(c)))
                    .collect();
                let assigned = donors.iter().any(|f| {
                    page.careas
                        .iter()
                        .find(|c| c.id == f.id)
                        .map(|c| c.flow.is_some() || c.layout.is_some())
                        .unwrap_or(false)
                });
                if assigned {
                    warnings.push(format!(
                        "'{}' is new, so it has no flow and no layout, and the blocks in it \
                         came out of a carea that had them. Assign them before the Codex \
                         reads this page.",
                        minted.id
                    ));
                }
            }
            // A minted line has no baseline and no measured x-height, which is what
            // heading typography is read from.
            ContainerKind::Line => warnings.push(format!(
                "'{}' is new, so it has no baseline and no x-height of its own: those are \
                 measured by the recogniser, not derived from the words. Heading detection \
                 reads them, so check anything that depends on this line's typography.",
                minted.id
            )),
            ContainerKind::Block | ContainerKind::Page => {}
        }
    }

    warnings
}

/// Whether a container's box can be recomputed from what it holds.
///
/// `rebuild_bbox` sets an empty container's box to the empty rectangle, which would throw
/// away the one thing an empty frame is: a position on the paper. Tesseract emits such
/// blocks on its own -- the right box with no lines in it -- and keeping one over a region
/// to be rescanned is a deliberate use of this tool, so a container with nothing inside to
/// measure keeps the box it had.
fn box_is_derivable<T>(children: &[T]) -> bool {
    !children.is_empty()
}

/// Replace the page's careas with the plan.
fn rebuild_careas(page: &mut HocrPage, plan: &[Planned]) {
    let mut shells: HashMap<String, HocrCarea> = HashMap::new();
    let mut blocks: HashMap<String, HocrBlock> = HashMap::new();
    for mut carea in page.careas.drain(..) {
        for block in carea.blocks.drain(..) {
            blocks.insert(block.id.clone(), block);
        }
        shells.insert(carea.id.clone(), carea);
    }

    page.careas = plan
        .iter()
        .map(|p| {
            let mut carea = p
                .source
                .as_ref()
                .and_then(|id| shells.remove(id))
                .unwrap_or_else(|| fresh_carea(&p.id));
            carea.id = p.id.clone();
            carea.blocks = p
                .children
                .iter()
                .filter_map(|id| blocks.remove(id))
                .collect();
            if box_is_derivable(&carea.blocks) {
                carea.rebuild_bbox();
            }
            carea
        })
        .collect();

    // The page's own box is the scan and not the union of its careas, so it is left alone
    // -- the same reasoning as insert_careas_by_position.
}

/// Replace one carea's blocks with the plan.
fn rebuild_blocks(page: &mut HocrPage, parent: &str, plan: &[Planned]) {
    let Some(carea) = page.careas.iter_mut().find(|c| c.id == parent) else {
        return;
    };

    let mut shells: HashMap<String, HocrBlock> = HashMap::new();
    let mut lines: HashMap<String, HocrLine> = HashMap::new();
    for mut block in carea.blocks.drain(..) {
        for line in block.lines.drain(..) {
            lines.insert(line.id.clone(), line);
        }
        shells.insert(block.id.clone(), block);
    }

    carea.blocks = plan
        .iter()
        .map(|p| {
            let mut block = match p.source.as_ref().and_then(|id| shells.remove(id)) {
                Some(mut kept) => {
                    kept.metrics = None;
                    kept.hints = kept_hints(&kept.hints);
                    kept
                }
                None => fresh_block(&p.id),
            };
            block.id = p.id.clone();
            block.lines = p
                .children
                .iter()
                .filter_map(|id| lines.remove(id))
                .collect();
            if box_is_derivable(&block.lines) {
                block.rebuild_bbox();
            }
            block
        })
        .collect();

    if box_is_derivable(&carea.blocks) {
        carea.rebuild_bbox();
    }
}

/// Replace one block's lines with the plan.
fn rebuild_lines(page: &mut HocrPage, parent: &str, plan: &[Planned]) {
    for carea in page.careas.iter_mut() {
        let Some(block) = carea.blocks.iter_mut().find(|b| b.id == parent) else {
            continue;
        };

        let mut shells: HashMap<String, HocrLine> = HashMap::new();
        let mut words = HashMap::new();
        for mut line in block.lines.drain(..) {
            for word in line.words.drain(..) {
                words.insert(word.id.clone(), word);
            }
            shells.insert(line.id.clone(), line);
        }

        block.lines = plan
            .iter()
            .map(|p| {
                let mut line = p
                    .source
                    .as_ref()
                    .and_then(|id| shells.remove(id))
                    .unwrap_or_default();
                line.level = "line".to_string();
                line.id = p.id.clone();
                line.words = p
                    .children
                    .iter()
                    .filter_map(|id| words.remove(id))
                    .collect();
                if box_is_derivable(&line.words) {
                    line.rebuild_bbox();
                }
                line
            })
            .collect();

        block.metrics = None;
        block.hints = kept_hints(&block.hints);
        if box_is_derivable(&block.lines) {
            block.rebuild_bbox();
        }
        if box_is_derivable(&carea.blocks) {
            carea.rebuild_bbox();
        }
        return;
    }
}

/// What a rebuilt block keeps of its hints.
///
/// The `test_*` verdicts are read off the lines the block had, so a block holding
/// different lines has no business carrying them: they are cleared, and the next metrics
/// pass works them out again. An `Assigned` verdict is not derived at all -- it is the
/// operator's own decision about this paragraph's edge, taken in the UI or over MCP -- and
/// a block that keeps its id keeps that decision. Overwriting it would be an agent
/// quietly undoing manual work.
fn kept_hints(hints: &HocrBlockHints) -> HocrBlockHints {
    let keep = |e: Evidence| match e {
        Evidence::Assigned(_) => e,
        _ => Evidence::Untested,
    };
    HocrBlockHints {
        test_x_indent: Evidence::Untested,
        test_x_dedent: Evidence::Untested,
        test_hyphenation: Evidence::Untested,
        test_y_advance: Evidence::Untested,
        test_y_reverse: Evidence::Untested,
        test_preceding_terminal: Evidence::Untested,
        test_following_terminal: Evidence::Untested,
        break_from_preceding: keep(hints.break_from_preceding),
        break_from_following: keep(hints.break_from_following),
        conflict_with_preceding: Evidence::Untested,
        conflict_with_following: Evidence::Untested,
    }
}

fn fresh_carea(id: &str) -> HocrCarea {
    HocrCarea {
        level: "carea".to_string(),
        id: id.to_string(),
        bbox: crate::hocr_parser::HocrBbox::empty(),
        flow: None,
        layout: None,
        blocks: vec![],
        unknowns: vec![],
    }
}

fn fresh_block(id: &str) -> HocrBlock {
    HocrBlock {
        level: "block".to_string(),
        id: id.to_string(),
        bbox: crate::hocr_parser::HocrBbox::empty(),
        lang: None,
        hints: HocrBlockHints::default(),
        metrics: None,
        kind: HocrBlockKind::Paragraph,
        // Derived from the structure, never authoritative, and a new block's lines may
        // have come out of two sections. The next mapping rebuild fills it in.
        in_section_pf: None,
        lines: vec![],
    }
}

#[cfg(test)]
mod tests;
