import { describe, expect, it } from 'vitest';
import { commonValue, describeValues, elideValues } from './fieldValues';

describe('commonValue', () => {
    it('answers with the value they all carry', () => {
        expect(commonValue(['IV', 'IV', 'IV'])).toBe('IV');
    });

    it('answers null where they differ', () => {
        expect(commonValue(['IV', 'V'])).toBeNull();
    });

    it('answers null for an empty pick', () => {
        expect(commonValue([])).toBeNull();
    });

    it('treats an unset value as a value, and not as agreement', () => {
        // Two sections with no pure_title agree that it is unset; one with and
        // one without do not, and a field that said 'The Mongol Invasion' for
        // both would be a lie the Save button would then write.
        expect(commonValue(['', ''])).toBe('');
        expect(commonValue(['', 'The Mongol Invasion'])).toBeNull();
    });
});

describe('elideValues', () => {
    it('quotes the ends of the pick in book order', () => {
        expect(elideValues(['The King\'s Announcement', 'The Siege', 'Epilogue']))
            .toBe('The King\'s Announcement | … | Epilogue');
    });

    it('shows two values whole', () => {
        expect(elideValues(['Prologue', 'Epilogue'])).toBe('Prologue | Epilogue');
    });

    it('counts distinct values, not rows', () => {
        // Twenty chapters carrying two prefixes between them read as those two.
        const values = Array.from({ length: 20 }, (_, i) => i < 10 ? 'Chapter' : 'Appendix');
        expect(elideValues(values)).toBe('Chapter | Appendix');
    });

    it('keeps the order the values first appear in', () => {
        expect(elideValues(['c', 'a', 'c', 'b'])).toBe('c | … | b');
    });

    it('marks an unset value among set ones', () => {
        expect(elideValues(['', 'Epilogue'])).toBe('— | Epilogue');
    });

    it('is empty for an empty pick', () => {
        expect(elideValues([])).toBe('');
    });
});

describe('describeValues', () => {
    it('reads a shared value back plainly', () => {
        expect(describeValues(['ch4.sec1', 'ch4.sec1'])).toBe('ch4.sec1');
    });

    it('elides values that differ', () => {
        expect(describeValues(['p-012', 'p-040', 'p-099'])).toBe('p-012 | … | p-099');
    });

    it('writes nothing at all as an em dash', () => {
        expect(describeValues([])).toBe('—');
        expect(describeValues(['', ''])).toBe('—');
    });
});
