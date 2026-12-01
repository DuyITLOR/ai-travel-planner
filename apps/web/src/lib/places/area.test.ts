import { describe, expect, it } from 'vitest';
import { inBounds } from './area';
import type { Bounds } from './map';

const QUAN_1: Bounds = [
  [106.69, 10.77],
  [106.71, 10.79],
];

describe('inBounds', () => {
  it('điểm giữa khung thì trong', () => {
    expect(inBounds({ lat: 10.78, lon: 106.7 }, QUAN_1)).toBe(true);
  });

  it('điểm trên cạnh và ở góc tính là trong', () => {
    expect(inBounds({ lat: 10.77, lon: 106.7 }, QUAN_1)).toBe(true);
    expect(inBounds({ lat: 10.78, lon: 106.71 }, QUAN_1)).toBe(true);
    expect(inBounds({ lat: 10.79, lon: 106.69 }, QUAN_1)).toBe(true);
  });

  it('ngoài theo vĩ độ thì ngoài', () => {
    expect(inBounds({ lat: 10.7901, lon: 106.7 }, QUAN_1)).toBe(false);
    expect(inBounds({ lat: 10.7699, lon: 106.7 }, QUAN_1)).toBe(false);
  });

  it('ngoài theo kinh độ thì ngoài', () => {
    expect(inBounds({ lat: 10.78, lon: 106.7101 }, QUAN_1)).toBe(false);
    expect(inBounds({ lat: 10.78, lon: 106.6899 }, QUAN_1)).toBe(false);
  });
});
