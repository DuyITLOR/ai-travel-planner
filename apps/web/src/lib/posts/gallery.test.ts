import { describe, expect, it } from 'vitest';
import { nextIndex } from './gallery';

describe('nextIndex', () => {
  it('qua lại trong khoảng', () => {
    expect(nextIndex(0, 1, 3)).toBe(1);
    expect(nextIndex(2, -1, 3)).toBe(1);
  });

  it('dừng ở hai đầu, không quay vòng', () => {
    expect(nextIndex(2, 1, 3)).toBe(2);
    expect(nextIndex(0, -1, 3)).toBe(0);
  });

  it('không có ảnh thì về 0', () => {
    expect(nextIndex(5, 1, 0)).toBe(0);
  });
});
