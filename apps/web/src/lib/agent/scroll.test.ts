import { describe, expect, it } from 'vitest';
import { isNearBottom } from './scroll';

describe('isNearBottom', () => {
  it('is true at the bottom', () => {
    expect(isNearBottom({ scrollHeight: 2000, scrollTop: 1400, clientHeight: 600 }, 80)).toBe(true);
  });

  it('is true at exactly the threshold', () => {
    expect(isNearBottom({ scrollHeight: 2000, scrollTop: 1320, clientHeight: 600 }, 80)).toBe(true);
  });

  it('is false one pixel past the threshold', () => {
    expect(isNearBottom({ scrollHeight: 2000, scrollTop: 1319, clientHeight: 600 }, 80)).toBe(
      false,
    );
  });

  it('is true when the content is shorter than the box', () => {
    expect(isNearBottom({ scrollHeight: 300, scrollTop: 0, clientHeight: 600 }, 80)).toBe(true);
  });
});
