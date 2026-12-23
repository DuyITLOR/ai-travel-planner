import { describe, expect, it } from 'vitest';
import { adminLogsQuery, fieldText, parseLogSearch } from './logs';

const ID = '9a7b3c2d-4e5f-4a6b-8c7d-0e1f2a3b4c5d';

describe('admin log search (admin.md 5.18)', () => {
  it('keeps a hyphenated UUID, trimmed and in lower case', () => {
    expect(parseLogSearch({ id: `  ${ID.toUpperCase()} ` })).toEqual({
      search: { id: ID },
      query: ID.toUpperCase(),
      invalid: false,
    });
  });

  it('marks any other id invalid and never sends it', () => {
    for (const bad of ['x', ID.replace(/-/g, ''), `{${ID}}`, `urn:uuid:${ID}`, `${ID}' or 1=1`]) {
      const parsed = parseLogSearch({ id: bad });
      expect(parsed.invalid).toBe(true);
      expect(parsed.search.id).toBeUndefined();
    }
    expect(parseLogSearch({ id: ['a', 'b'] }).invalid).toBe(false);
  });

  it('accepts the levels of the contract only', () => {
    expect(parseLogSearch({ level: 'WARN' }).search.level).toBe('WARN');
    expect(parseLogSearch({ level: 'ERROR' }).search.level).toBe('ERROR');
    for (const bad of ['warn', 'INFO', '', ['WARN']]) {
      expect(parseLogSearch({ level: bad }).search.level).toBeUndefined();
    }
  });

  it('builds the api query, encoded, and nothing when empty', () => {
    expect(adminLogsQuery({})).toBe('');
    expect(adminLogsQuery({ id: ID, level: 'WARN' })).toBe(`?id=${ID}&level=WARN`);
    expect(adminLogsQuery({ id: 'a&b=c' })).toBe('?id=a%26b%3Dc');
  });

  it('writes a field value like stdout', () => {
    expect(fieldText('plain')).toBe('plain');
    expect(fieldText(12)).toBe('12');
    expect(fieldText({ a: [1] })).toBe('{"a":[1]}');
  });
});
