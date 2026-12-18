// @vitest-environment jsdom
import { describe, it, expect } from 'vitest';
import { renderMarkdown } from './renderMarkdown';

/**
 * The sanitizing half is the point of this helper, so that is what is pinned
 * hardest here. These cases are the shapes something dangerous would actually
 * arrive in: markup the recogniser read off a page and the agent copied into a
 * note, or a brief carried in from somewhere else.
 *
 * The cases that keep things are as load-bearing as the cases that strip them.
 * A sanitizer that quietly eats a table an agent wrote is a bug the user would
 * report as "the notes are missing a bit", which is much harder to find.
 */

describe('renderMarkdown', () => {
    it('renders the markdown an agent actually writes', () => {
        const html = renderMarkdown(
            '## Page naming\n\n- Front matter is `prolog-N`\n- The body is **side-NNN**',
        );
        expect(html).toContain('<h2>Page naming</h2>');
        expect(html).toContain('<strong>side-NNN</strong>');
        expect(html).toContain('<code>prolog-N</code>');
        expect(html).toContain('<li>');
    });

    it('keeps a table, which is how an agent writes a page mapping', () => {
        const html = renderMarkdown('| printed | scan |\n| --- | --- |\n| vi | prolog-5 |');
        expect(html).toContain('<table>');
        expect(html).toContain('prolog-5');
    });

    it('leaves prose punctuation alone', () => {
        // A stray pair of underscores inside a scan stem must not turn into
        // silent emphasis: these names are the one thing in the notes that has
        // to be copied character for character.
        expect(renderMarkdown('Named pol_rus1_side_011 in the manifest.')).toContain(
            'pol_rus1_side_011',
        );
    });

    it('drops a script tag', () => {
        const html = renderMarkdown('Fine prose.\n\n<script>alert(1)</script>');
        expect(html).not.toContain('<script');
        expect(html).not.toContain('alert(1)');
        expect(html).toContain('Fine prose.');
    });

    it('drops an event handler on smuggled markup', () => {
        const html = renderMarkdown('<img src="x" onerror="alert(1)">');
        expect(html).not.toContain('onerror');
        expect(html).not.toContain('alert(1)');
    });

    it('drops a javascript: link but keeps its text', () => {
        const html = renderMarkdown('[press here](javascript:alert(1))');
        expect(html).not.toContain('javascript:');
        expect(html).toContain('press here');
    });

    it('drops inline svg, which markdown prose has no business carrying', () => {
        const html = renderMarkdown('<svg><use href="#x" /></svg>');
        expect(html).not.toContain('<svg');
    });

    it('breaks single newlines only when the source is written that way', () => {
        expect(renderMarkdown('one\ntwo')).not.toContain('<br');
        expect(renderMarkdown('one\ntwo', { breaks: true })).toContain('<br');
    });

    it('renders nothing for nothing', () => {
        expect(renderMarkdown('')).toBe('');
        expect(renderMarkdown('   \n  ')).toBe('');
        expect(renderMarkdown(null)).toBe('');
        expect(renderMarkdown(undefined)).toBe('');
    });
});
