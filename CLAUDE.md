# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

The AetherGraph Engine is an automatic system for ingestion, transcription, and indexing of scanned books and documents. It preserves physical layout, structural hierarchy (chapters/subchapters/footnotes), and enables flexible search (vector, PostgreSQL FTS, selective chapter inclusion). An interactive UI allows manual correction of OCR errors.

The author has a working but non-public Django/PostgreSQL/BeautifulSoup prototype (hOCR processing) that this project rewrites for public release.

## Status

In development. Stack chosen: Rust/Axum backend + Vue 3/Vite frontend.

## Architecture

Two apps under `Apps/`:

**`Apps/AetherGraph/`** — Rust/Axum web server (port 8080)
- `src/main.rs` — entry point, binds listener
- `src/state.rs` — `AppState` (holds `projects_dir: PathBuf`, read from `PROJECTS_DIR` env var, defaults to `./projects`)
- `src/routes/mod.rs` — combines API router with static file fallback; `build_router()` is the entry point
- `src/routes/projects/` — project handlers, models, storage, forms, images
- `static/` — Vue production build output goes here (gitignored); embedded into binary via `rust-embed` at compile time

**`Apps/AetherGraph-UI/`** — Vue 3 + TypeScript + Vite (dev port 5173)
- `vite.config.ts` — `build.outDir` points to `../AetherGraph/static`; `/api` proxied to `http://127.0.0.1:8080` in dev
- Single-file components always order their blocks `<template>` → `<script setup lang="ts">` → `<style scoped>`. No exceptions; a component in any other order is a bug to fix while you are in the file.

**MCP server** — `Apps/AetherGraph/src/mcp/`
- The server instructions in `get_info` are orientation only, and are the whole of
  `src/mcp/guides/orientation.md`. They go into an agent's system prompt and at least one
  client truncates them, so a paragraph added there pushes the tail out of sight. A test
  holds them under 2,000 characters.
- Procedure — how to do a job over several pages, what to settle with the user, what
  cannot be undone — goes in a guide topic: a file in `src/mcp/guides/`, registered in
  `src/mcp/guide.rs`, fetched by the agent with the `guide` tool and shown to the user on
  the project's Agent page. Never add it to the instructions.
- A tool description keeps what one call needs and points at the topic for the rest.

The Ingestor handles scanned image/PDF ingestion, page naming, and section structure creation. See [Documentation/Planning/Ingestor.md](Documentation/Planning/Ingestor.md) for full spec.

The Bindery exports a whole book out of the per-section Markdown the Codex compiled. It writes to `exports/`, beside `projects/`, and compiles nothing itself. See [Documentation/Planning/Bindery.md](Documentation/Planning/Bindery.md).

An agent working on a book keeps its own notes beside it: `projects/CLAUDE.md`, `projects/<machine-name>/agent/NOTES.md` and `projects/<machine-name>/agent/tools/`. The UI reads and edits them on the project's Agent page. See [Documentation/Planning/AgentFiles.md](Documentation/Planning/AgentFiles.md).

**Transcription/Indexing** — planned follow-on components (not yet specified).

## Future considerations

Things decided against for now, recorded so they are not re-litigated from
scratch. None of these is work to start unasked.

- The UI's per-element merge and split endpoints in `handlers_api_hocr.rs` could
  one day delegate to the MCP `shuffle` engine, which is a superset of both.
  Deliberately not done while `shuffle` is new: the UI endpoints are in daily
  use, and one engine behind both would make a regression in it a regression
  everywhere.

## Development Commands

**Rust server** (from `Apps/AetherGraph/`):
```bash
cargo build           # compile
cargo run             # run on http://127.0.0.1:8080
cargo watch -x run    # auto-restart on file changes (install: cargo install cargo-watch)
```

**Vue frontend** (from `Apps/AetherGraph-UI/`):
```bash
npm run dev     # dev server with HMR on http://localhost:5173
npm run build   # compile into Apps/AetherGraph/static/ (do before cargo build for production)
npm test        # vitest, for the plain TypeScript under src/utils/
```

**Production build order:** `npm run build` → `cargo build --release`

## When to commit

- Don't commit until I say the work is ready. Finish the change, tell me what
  you did, and leave the working tree for me to look at.
- The exception is a big change where you would genuinely rather land it in
  steps -- a refactor with a safe point halfway, say. Commit along the way
  there without asking; just say that you did.

## PR procedure

- Each week (Monday-Friday) the planners and testers branch off from 'main' into a planning branch. This is the "planning branch". Some coding will also take place, but mostly research and adjustments. Unit testing as well. Comments are added to a planning github issue that goes with the branch.
- Each weekend (Saturday-Sunday) is where the actual development happens. First order of business is to wrap up the planning branch.
- When the weekend finishes, the result is squash merged into the main branch.
- Copy PR description into the squash commit.
- Leave numbers out of the PR title. GitHub appends the PR number itself on
  merge, and the PR already records which branch was merged, so citing the
  branch or the planning issue in the title is duplicated effort.
- The one exception is the week number: a PR for a branch named
  `planning/week-xx` must have a title that begins `Planning week XX - `,
  followed by the rest of the title.
- This is a one-person team, so keep git and PR overhead to a minimum. Don't ask
  which issue number to cite, don't hand-add cross-references GitHub already
  tracks, and don't propose extra ceremony (per-concern commits, changelog
  files, manual issue links) unless asked for it.
- The PR message must look like:

```
[Briefly, what is accomplished with this PR? Example:]
Adding a deeper exploration level below each entity in the categorised entity lists.

Summary

[List of items that has taken place during the branch. Example:]
* Adds a collapsible box below the entity (collapsed on reload, non-persistent)
* Requests from the backend a json body for the expanded entit
* Displays the key information from the server. If the user further expands sub elements, displays them too. 

Test plan

[Lists of instructions for a human tester. Must contain the markdown-friendly [ ] checkbox container. Example:]
* [ ] Open a section in a book containing entities. The list should be brief and condensed
* [ ] Click on a name, a box should open up below the name which shows mentions
* [ ] Click on a mention, it should expand with a quote and a link to the paragraph containing it
```

Unlike other projects, we run development and testing staggered. The developers simply merge in the PR and copies the description into the squash commit. 
The testers will later come back to the PR (now closed) and perform all the instructions in the test plan. If any fails, they will give feedback in the planning github issue.