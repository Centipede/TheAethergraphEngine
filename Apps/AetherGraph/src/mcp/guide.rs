//! The agent-facing documentation: an orientation, and one topic per job.
//!
//! Why this module exists. The server instructions in [`crate::mcp`]'s `get_info` go into
//! the agent's system prompt, and at least one client truncates them -- a live session
//! reported its copy ending mid-word about 4,100 characters in, which at the time cut off
//! the layout procedure and would now drop the flows pass, OCR correction and the whole
//! work-item protocol with it. Prose added to the instructions does not merely fail to
//! arrive; it pushes the tail further out. So the instructions are kept to orientation
//! that fits inside any plausible budget, and everything procedural lives here, fetched by
//! the `guide` tool when it is relevant. Tool descriptions are not scarce in the same way:
//! a client that lists tools lazily pays for a description only when the agent reaches for
//! it, which is exactly when the guidance is wanted.
//!
//! Why a tool rather than MCP resources, which are the protocol's own answer to this:
//! resource support across clients is uneven, while a tool is advertised and invoked
//! everywhere. The user never types anything to make this work -- the agent calls `guide`
//! itself, like any other tool.
//!
//! The prose is in `guides/*.md` and reaches the binary through `include_str!`, so it is
//! proof-read as Markdown rather than as backslash-continued Rust string literals. The
//! previous instructions announced "three things to know" and then listed four, which is
//! what reviewing prose in that form costs.
//!
//! The same files are served over REST at `/api/agent/guide`, so the Agent page can show
//! the user exactly what the server tells an agent. One source, two readers.

/// One guide topic: the name an agent asks for, a line saying when to read it, and the
/// Markdown itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Topic {
    pub name: &'static str,
    /// When to read this topic. Short enough to list in the `guide` tool's description,
    /// which is how an agent knows a topic exists without fetching it.
    pub summary: &'static str,
    pub body: &'static str,
}

/// The server instructions, and the `instructions` topic, which are the same text: a
/// client that truncated the first can ask for the second.
pub const ORIENTATION: &str = include_str!("guides/orientation.md");

/// Every topic, in the order they are listed to an agent: the jobs first, in the order a
/// book goes through them, and the orientation repeat last.
pub const TOPICS: &[Topic] = &[
    Topic {
        name: "hints",
        summary: "marking regions for the recogniser, and why a hint waits for a rescan",
        body: include_str!("guides/hints.md"),
    },
    Topic {
        name: "toc-markup",
        summary: "marking a book's headings up from its table of contents",
        body: include_str!("guides/toc-markup.md"),
    },
    Topic {
        name: "structure",
        summary: "the section tree: codes, the two paths, and adding parallel flows",
        body: include_str!("guides/structure.md"),
    },
    Topic {
        name: "layouts",
        summary: "assigning layouts to a range of pages",
        body: include_str!("guides/layouts.md"),
    },
    Topic {
        name: "flows",
        summary: "assigning flows, and how that pass differs from layouts",
        body: include_str!("guides/flows.md"),
    },
    Topic {
        name: "careas",
        summary: "consolidating careas the recogniser cut apart, and what a merge costs",
        body: include_str!("guides/careas.md"),
    },
    Topic {
        name: "shuffling",
        summary: "putting content in the right frames: regrouping careas, blocks, lines \
                  and words by declaring the result",
        body: include_str!("guides/shuffling.md"),
    },
    Topic {
        name: "ocr-correction",
        summary: "retyping what the recogniser misread",
        body: include_str!("guides/ocr-correction.md"),
    },
    Topic {
        name: "work-items",
        summary: "the queue you and the user share: filing, reading and closing items",
        body: include_str!("guides/work-items.md"),
    },
    Topic {
        name: "stopping",
        summary: "what to do with a page you cannot finish",
        body: include_str!("guides/stopping.md"),
    },
    Topic {
        name: "instructions",
        summary: "the server instructions again, whole, for a client that cut them short",
        body: ORIENTATION,
    },
];

/// The topic by that name, if there is one.
pub fn topic(name: &str) -> Option<&'static Topic> {
    let wanted = name.trim().to_ascii_lowercase();
    TOPICS.iter().find(|t| t.name == wanted)
}

/// Every topic name, comma-separated, for error messages and tool descriptions.
pub fn names() -> String {
    TOPICS
        .iter()
        .map(|t| t.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The `guide` tool's own description, with every topic listed from [`TOPICS`].
///
/// Built here rather than written into the `#[tool]` attribute so that adding a topic
/// cannot leave the tool advertising the old list. An agent picks a topic from this, so a
/// topic missing here is a topic nobody reads.
pub fn tool_description() -> String {
    let catalogue = TOPICS
        .iter()
        .map(|t| format!("{} -- {}", t.name, t.summary))
        .collect::<Vec<_>>()
        .join("; ");

    format!(
        "How to carry out a job in AetherGraph, a topic at a time. Read the topic before \
         the first call of a run, not after a page has gone wrong: it is where the \
         procedure, the judgement calls and the things that cannot be undone are written \
         down, and the server instructions deliberately do not repeat it. The topics are: \
         {catalogue}. Pass several names in one call. This reads documentation and \
         touches no book."
    )
}

/// The requested topics as one Markdown document, each under a heading naming the topic
/// so an agent that asked for several can tell them apart.
///
/// An unknown name fails the whole call rather than being skipped: a run that quietly
/// carried on without the procedure it asked for is the failure this module exists to
/// prevent.
pub fn render(topics: &[String]) -> Result<String, String> {
    if topics.is_empty() {
        return Err(format!(
            "Name at least one topic. The topics are: {}.",
            names()
        ));
    }

    let mut out = String::new();
    for name in topics {
        let found = topic(name).ok_or_else(|| {
            format!(
                "There is no guide topic '{}'. The topics are: {}.",
                name.trim(),
                names()
            )
        })?;
        if !out.is_empty() {
            out.push_str("\n\n---\n\n");
        }
        out.push_str(found.body.trim_end());
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The budget the orientation has to fit in.
    ///
    /// The one measurement we have is a client that cut the instructions mid-word around
    /// 4,100 characters. This is well under half of that, because the next client may be
    /// stricter and because an agent reads the whole of a short orientation and skims a
    /// long one. Prose that does not fit belongs in a topic, which is free.
    const ORIENTATION_BUDGET: usize = 2_000;

    #[test]
    fn orientation_fits_the_instruction_budget() {
        let len = ORIENTATION.chars().count();
        assert!(
            len <= ORIENTATION_BUDGET,
            "the server instructions are {len} characters, over the {ORIENTATION_BUDGET} \
             budget. Move the procedure into a guide topic rather than raising this."
        );
    }

    #[test]
    fn orientation_names_every_topic_it_sends_an_agent_to() {
        for t in TOPICS {
            if t.name == "instructions" {
                continue;
            }
            assert!(
                ORIENTATION.contains(t.name),
                "topic '{}' exists but the orientation never names it, so an agent has no \
                 way to learn it is there",
                t.name
            );
        }
    }

    /// Every topic the orientation and the topics themselves point at must resolve. A
    /// `guide(["layuots"])` in our own prose teaches an agent a name that fails.
    #[test]
    fn every_referenced_topic_resolves() {
        let mut sources = vec![("orientation", ORIENTATION)];
        sources.extend(TOPICS.iter().map(|t| (t.name, t.body)));

        for (where_, text) in sources {
            for referenced in referenced_topics(text) {
                assert!(
                    topic(&referenced).is_some(),
                    "{where_} points at guide topic '{referenced}', which does not exist"
                );
            }
        }
    }

    /// Topic names inside `guide(["a", "b"])` in a piece of prose.
    fn referenced_topics(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        for (_, rest) in text.match_indices("guide([").map(|(i, _)| (i, &text[i + 7..])) {
            let Some(end) = rest.find(')') else { continue };
            for part in rest[..end].split(',') {
                let name = part.trim().trim_matches(['"', '\'', ']']).trim();
                if !name.is_empty() {
                    found.push(name.to_string());
                }
            }
        }
        found
    }

    #[test]
    fn no_topic_file_is_orphaned() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/mcp/guides");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .expect("guides directory")
            .map(|e| e.expect("guide entry").file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md"))
            .collect();
        on_disk.sort();

        let mut compiled: Vec<String> = TOPICS
            .iter()
            .filter(|t| t.name != "instructions")
            .map(|t| format!("{}.md", t.name))
            .collect();
        compiled.push("orientation.md".to_string());
        compiled.sort();

        assert_eq!(
            on_disk, compiled,
            "a file in src/mcp/guides is not reachable as a topic, or a topic names a file \
             that is not there"
        );
    }

    #[test]
    fn unknown_topic_is_refused_with_the_list() {
        let err = render(&["layuots".to_string()]).unwrap_err();
        assert!(err.contains("layuots"));
        assert!(err.contains("layouts"));
    }

    #[test]
    fn several_topics_come_back_separated() {
        let out = render(&["layouts".to_string(), "flows".to_string()]).unwrap();
        assert!(out.contains("# Assigning layouts to a range of pages"));
        assert!(out.contains("# Assigning flows"));
        assert!(out.contains("\n---\n"));
    }

    #[test]
    fn topic_names_are_case_insensitive_and_forgiving_of_space() {
        assert_eq!(topic(" Layouts ").map(|t| t.name), Some("layouts"));
    }
}
