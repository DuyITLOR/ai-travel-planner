import { describe, expect, it } from 'vitest';
import { SPREAD_METERS, spreadDuplicates } from './spread';

const meters = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) => {
  const dLat = (a.lat - b.lat) * 111_320;
  const dLon = (a.lon - b.lon) * 111_320 * Math.cos((a.lat * Math.PI) / 180);
  return Math.hypot(dLat, dLon);
};

describe('spreadDuplicates', () => {
  it('leaves points at distinct coordinates untouched', () => {
    const points = [
      { id: 'a', lat: 10.77, lon: 106.7 },
      { id: 'b', lat: 10.78, lon: 106.71 },
    ];
    expect(spreadDuplicates(points)).toEqual(points);
  });

  it('moves points that share a coordinate apart, each SPREAD_METERS from the original', () => {
    const at = { lat: 10.778157, lon: 106.701893 };
    const out = spreadDuplicates([
      { id: 'a', ...at },
      { id: 'b', ...at },
      { id: 'c', lat: 10.8, lon: 106.75 },
    ]);
    const [a, b, c] = out;
    expect(a && b && c).toBeTruthy();
    if (!a || !b || !c) return;
    expect(meters(a, at)).toBeCloseTo(SPREAD_METERS, 0);
    expect(meters(b, at)).toBeCloseTo(SPREAD_METERS, 0);
    expect(meters(a, b)).toBeCloseTo(2 * SPREAD_METERS, 0);
    expect(c).toEqual({ id: 'c', lat: 10.8, lon: 106.75 });
    expect(out.map((p) => p.id)).toEqual(['a', 'b', 'c']);
  });

  it('gives every member of a larger group its own position', () => {
    const at = { lat: 10.7, lon: 106.7 };
    const out = spreadDuplicates([1, 2, 3, 4].map((n) => ({ id: String(n), ...at })));
    expect(new Set(out.map((p) => `${p.lat},${p.lon}`)).size).toBe(4);
  });
});
