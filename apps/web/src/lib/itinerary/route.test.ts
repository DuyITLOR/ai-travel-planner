import { describe, expect, it } from 'vitest';
import { routeBounds, routeDays } from './route';

const stop = (placeId: string, start = '09:00', end = '10:00') => ({
  placeId,
  name: `Điểm ${placeId}`,
  start,
  end,
});

const places = [
  { id: 'p001', lat: 10.78, lon: 106.7 },
  { id: 'p002', lat: 10.77, lon: 106.69 },
  { id: 'p003', lat: 0, lon: 0 },
  { id: 'p004', lat: Number.NaN, lon: 106.7 },
];

describe('routeDays', () => {
  it('keeps the order of the day and numbers stops from 1', () => {
    const [day] = routeDays([{ day: '2026-12-05', stops: [stop('p002'), stop('p001')] }], places);
    expect(day?.points.map((p) => [p.order, p.placeId])).toEqual([
      [1, 'p002'],
      [2, 'p001'],
    ]);
    expect(day?.missing).toBe(0);
  });

  it('skips stops without usable coordinates but keeps the numbering of the schedule', () => {
    const [day] = routeDays(
      [{ day: '2026-12-05', stops: [stop('p003'), stop('p404'), stop('p004'), stop('p001')] }],
      places,
    );
    expect(day?.points.map((p) => p.order)).toEqual([4]);
    expect(day?.missing).toBe(3);
  });

  it('returns one route per day, empty days included', () => {
    const days = routeDays(
      [
        { day: '2026-12-05', stops: [stop('p001')] },
        { day: '2026-12-06', stops: [] },
      ],
      places,
    );
    expect(days.map((d) => [d.day, d.points.length])).toEqual([
      ['2026-12-05', 1],
      ['2026-12-06', 0],
    ]);
  });
});

describe('routeBounds', () => {
  it('is null without points', () => {
    expect(routeBounds([])).toBeNull();
  });

  it('wraps every point', () => {
    expect(
      routeBounds([
        { lat: 10.78, lon: 106.7 },
        { lat: 10.75, lon: 106.72 },
      ]),
    ).toEqual([
      [106.7, 10.75],
      [106.72, 10.78],
    ]);
  });
});
