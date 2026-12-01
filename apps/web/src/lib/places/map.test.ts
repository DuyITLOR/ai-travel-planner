import { describe, expect, it } from 'vitest';
import { focusBounds } from './map';

describe('focusBounds', () => {
  it('không có điểm thì null', () => {
    expect(focusBounds([])).toBeNull();
  });

  it('một điểm thì khung nhỏ quanh điểm đó', () => {
    const bounds = focusBounds([{ lat: 10.7, lon: 106.7 }]);
    expect(bounds).not.toBeNull();
    const [[minLon, minLat], [maxLon, maxLat]] = bounds ?? [
      [0, 0],
      [0, 0],
    ];
    expect(minLon).toBeLessThan(106.7);
    expect(maxLon).toBeGreaterThan(106.7);
    expect(minLat).toBeLessThan(10.7);
    expect(maxLat).toBeGreaterThan(10.7);
    expect(maxLon - minLon).toBeLessThan(0.05);
    expect(maxLat - minLat).toBeLessThan(0.05);
  });

  it('hai điểm thì đúng góc tây nam và đông bắc', () => {
    const bounds = focusBounds([
      { lat: 10.8, lon: 106.8 },
      { lat: 10.7, lon: 106.6 },
    ]);
    expect(bounds?.[0][0]).toBeCloseTo(106.6, 9);
    expect(bounds?.[0][1]).toBeCloseTo(10.7, 9);
    expect(bounds?.[1][0]).toBeCloseTo(106.8, 9);
    expect(bounds?.[1][1]).toBeCloseTo(10.8, 9);
  });

  it('điểm ở xa không kéo khung, vùng trung tâm vẫn nằm trọn trong khung', () => {
    const center = Array.from({ length: 20 }, (_, i) => ({
      lat: 10.77 + (i % 5) * 0.005,
      lon: 106.69 + Math.floor(i / 5) * 0.005,
    }));
    const cuChi = { lat: 11.06, lon: 106.46 };
    const bounds = focusBounds([...center, cuChi]);
    expect(bounds).not.toBeNull();
    const [[minLon, minLat], [maxLon, maxLat]] = bounds ?? [
      [0, 0],
      [0, 0],
    ];
    const inside = (p: { lat: number; lon: number }) =>
      p.lon >= minLon && p.lon <= maxLon && p.lat >= minLat && p.lat <= maxLat;
    expect(center.every(inside)).toBe(true);
    expect(inside(cuChi)).toBe(false);
  });
});
