import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { DIRECTIONS_POINTS_MAX, DIRECTIONS_PROBLEMS, Directions } from './directions';

const contract = readFileSync(
  new URL('../../../docs/contract/directions.md', import.meta.url),
  'utf8',
);

type Json = Record<string, unknown>;

function isObject(v: unknown): v is Json {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

/** Ví dụ 200 ở mục 3 của contract. */
function example(): Json {
  const json = /```json\n([\s\S]*?)\n```/.exec(contract)?.[1];
  expect(json).toBeDefined();
  const parsed: unknown = JSON.parse(json ?? '');
  if (!isObject(parsed)) throw new Error('the example is not an object');
  return parsed;
}

describe('DIRECTIONS_PROBLEMS', () => {
  it('khớp bảng lỗi ở mục 2 của contract', () => {
    const rows = contract
      .split('\n')
      .map((line) => /^\| `([a-z-]+)`\s*\| (\d{3})\s*\| ([^|]+?)\s*\|/.exec(line))
      .flatMap((m) => (m?.[1] && m[2] && m[3] ? [[m[1], Number(m[2]), m[3]] as const] : []));
    const inCode = Object.entries(DIRECTIONS_PROBLEMS).map(([slug, p]) => [
      slug,
      p.status,
      p.title,
    ]);
    expect(rows.length).toBe(7);
    expect([...rows].sort()).toEqual(inCode.sort());
  });
});

describe('Directions', () => {
  it('nhận ví dụ ở mục 3 của contract', () => {
    const parsed = Directions.parse(example());
    expect(parsed.places).toEqual(['p001', 'p004', 'p010']);
    expect(parsed.coordinates[0]).toEqual([106.69921, 10.77965]);
  });

  it('giữ trường lạ (bản sau có thể thêm trường)', () => {
    const parsed = Directions.parse({ ...example(), legs: [] });
    expect(parsed).toHaveProperty('legs');
  });

  it('từ chối distanceM hay durationS không phải số nguyên ≥ 0', () => {
    for (const patch of [
      { distanceM: 5230.5 },
      { distanceM: -1 },
      { distanceM: '5230' },
      { durationS: 840.2 },
      { durationS: Number.MAX_SAFE_INTEGER + 1 },
    ]) {
      expect(Directions.safeParse({ ...example(), ...patch }).success, JSON.stringify(patch)).toBe(
        false,
      );
    }
  });

  it('từ chối toạ độ ngoài khoảng hay sai dạng', () => {
    for (const bad of [
      [181, 10.7],
      [-180.5, 10.7],
      [106.7, 91],
      [106.7, -90.1],
      [106.7],
      [106.7, 10.7, 0],
      ['106.7', '10.7'],
    ]) {
      const body = { ...example(), coordinates: [[106.7, 10.7], bad] };
      expect(Directions.safeParse(body).success, JSON.stringify(bad)).toBe(false);
    }
  });

  it('cần từ 2 đến 5000 điểm', () => {
    const points = (n: number) => Array.from({ length: n }, () => [106.7, 10.77]);
    expect(Directions.safeParse({ ...example(), coordinates: points(1) }).success).toBe(false);
    expect(
      Directions.safeParse({ ...example(), coordinates: points(DIRECTIONS_POINTS_MAX) }).success,
    ).toBe(true);
    expect(
      Directions.safeParse({ ...example(), coordinates: points(DIRECTIONS_POINTS_MAX + 1) })
        .success,
    ).toBe(false);
  });
});
