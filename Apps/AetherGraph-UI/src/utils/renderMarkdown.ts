import DOMPurify from 'dompurify';
import { marked } from 'marked';

/**
 * Markdown to HTML for prose that was written somewhere else and is shown here
 * through `v-html`: the agent's `NOTES.md`, the shared brief, the server's own
 * guide topics.
 *
 * It exists to be the single place that sanitizes. Every `v-html` in this app
 * routes through here, so the day something arrives with `<img onerror=…>` in
 * it there is one function to harden rather than five call sites to find.
 * DOMPurify runs on the html profile alone: markdown prose has no business
 * carrying inline SVG or MathML, and that is where the more interesting
 * sanitizer bypasses live.
 *
 * That matters more here than it looks. `NOTES.md` is written by an agent out
 * of the text of a scanned book, so a page of OCR, a footnote or a table of
 * contents is upstream of this function. Nobody has to intend an injection for
 * one to arrive.
 *
 * Needs a DOM, which is the browser everywhere this app runs; a unit test that
 * calls it wants the `@vitest-environment jsdom` pragma.
 */

export interface RenderMarkdownOptions {
    /**
     * Turn a single newline into a line break.
     *
     * Per source, not a house style, because it is a fact about how the text
     * was written. Prose typed into a box uses blank lines for paragraphs and
     * means nothing by its wrapping, so breaks stay off; text written in
     * hard-wrapped lines needs them on, or its paragraphs collapse into a wall.
     */
    breaks?: boolean;
}

export function renderMarkdown(
    md: string | null | undefined,
    options: RenderMarkdownOptions = {},
): string {
    const source = (md ?? '').trim();
    if (!source) return '';

    const html = marked.parse(source, {
        async: false,
        gfm: true,
        breaks: options.breaks ?? false,
    });

    return DOMPurify.sanitize(html, { USE_PROFILES: { html: true } });
}
