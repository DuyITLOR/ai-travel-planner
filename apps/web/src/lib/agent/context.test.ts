import { describe, expect, it } from 'vitest';
import { contextLabel, contextPercent } from './context';

describe('contextPercent', () => {
  it('rounds to a whole percent', () => {
    expect(contextPercent({ tokens: 9840, limit: 65536 })).toBe(15);
    expect(contextPercent({ tokens: 3120, limit: 65536 })).toBe(5);
    expect(contextPercent({ tokens: 49152, limit: 65536 })).toBe(75);
    expect(contextPercent({ tokens: 327, limit: 65536 })).toBe(0);
    expect(contextPercent({ tokens: 1, limit: 2 })).toBe(50);
  });

  it('caps at 100 when tokens exceed the limit', () => {
    expect(contextPercent({ tokens: 65536, limit: 65536 })).toBe(100);
    expect(contextPercent({ tokens: 70000, limit: 65536 })).toBe(100);
    expect(contextPercent({ tokens: Number.MAX_SAFE_INTEGER, limit: 1 })).toBe(100);
  });

  it('is null without a context', () => {
    expect(contextPercent(null)).toBeNull();
  });
});

describe('contextLabel', () => {
  it('formats the numbers the Vietnamese way with the percent', () => {
    expect(contextLabel({ tokens: 9840, limit: 65536 })).toBe('9.840 / 65.536 token (15%)');
    expect(contextLabel({ tokens: 0, limit: 65536 })).toBe('0 / 65.536 token (0%)');
    expect(contextLabel({ tokens: 70000, limit: 65536 })).toBe('70.000 / 65.536 token (100%)');
  });

  it('is null without a context', () => {
    expect(contextLabel(null)).toBeNull();
  });
});
