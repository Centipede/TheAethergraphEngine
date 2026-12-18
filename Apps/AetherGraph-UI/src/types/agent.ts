/**
 * The agent's own files, as the server describes them.
 *
 * Mirrors `routes::projects::agent_files`. These are plain Markdown and plain
 * scripts the agent keeps on disk beside the book -- nothing here is a database
 * this app owns, which is why every shape carries its path and the time it was
 * last written: the agent may have rewritten the file since the page loaded.
 */

/** A Markdown file, as the editor needs it. */
export interface NoteDoc {
    /** Relative to the projects directory, e.g. `pol-rus1/agent/NOTES.md`. */
    path: string;
    /** False when nothing is there yet; `text` is then empty. */
    exists: boolean;
    text: string;
    /** RFC 3339, UTC, to the second. Null while the file does not exist. */
    modified: string | null;
    bytes: number;
}

/** A save, with the file as the editor last saw it. */
export interface NoteSave {
    text: string;
    base_modified: string | null;
    base_bytes: number | null;
}

/** One script under `agent/tools/`. */
export interface ToolFile {
    /** Relative to the tools folder, `/`-separated. */
    path: string;
    bytes: number;
    modified: string | null;
    /** Whether the viewer may fetch it: big files and symlinks are listed only. */
    readable: boolean;
}

export interface ToolListing {
    exists: boolean;
    files: ToolFile[];
    /** True when the walk was cut short, so the list is not the whole folder. */
    truncated: boolean;
}

export interface ToolDoc {
    path: string;
    text: string;
    bytes: number;
    modified: string | null;
}

/** What the project's Agent page opens with. */
export interface AgentOverview {
    folder: string;
    folder_exists: boolean;
    notes: NoteDoc;
    tools: ToolListing;
}

/**
 * One topic of the server's own guide, as `mcp::guide` compiles it in.
 *
 * Not a file on disk like the notes above: this is documentation built into the
 * binary, which an agent fetches with the `guide` tool. It is here because the
 * Agent page shows it beside the agent's own notes -- what the server says to
 * an agent, next to what the agent has worked out for itself.
 */
export interface GuideTopic {
    /** The name an agent passes to the `guide` tool. */
    name: string;
    /** When to read it. */
    summary: string;
    /** The Markdown itself. */
    body: string;
}

/** What the server tells every agent, from `GET /api/agent/guide`. */
export interface AgentGuide {
    /** The instructions sent in the MCP handshake, which become a system prompt. */
    instructions: string;
    /** Their length. A client with a smaller budget delivers them cut off. */
    instructions_chars: number;
    topics: GuideTopic[];
}
