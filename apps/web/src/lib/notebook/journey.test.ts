import { describe, expect, it } from 'vitest';
import {
  arcPath,
  distanceKm,
  distanceLabel,
  journeyAt,
  journeyKm,
  journeySketch,
  partialPath,
} from './journey';

const benThanh = { lat: 10.7725, lon: 106.698 };
const landmark = { lat: 10.7951, lon: 106.7218 };

describe('distanceKm và distanceLabel', () => {
  it('một độ vĩ khoảng 111,2 km, chiều nào cũng bằng nhau', () => {
    expect(distanceKm({ lat: 10, lon: 106 }, { lat: 11, lon: 106 })).toBeCloseTo(111.19, 1);
    expect(distanceKm(benThanh, landmark)).toBeCloseTo(distanceKm(landmark, benThanh), 10);
    expect(distanceKm(benThanh, benThanh)).toBe(0);
  });

  it('dưới 1 km ghi mét, từ 1 km ghi km với dấu phẩy', () => {
    expect(distanceLabel(0.847)).toBe('850 m');
    expect(distanceLabel(0.999)).toBe('1 km');
    expect(distanceLabel(2.34)).toBe('2,3 km');
  });
});

describe('arcPath và partialPath', () => {
  const path = arcPath(benThanh, landmark);

  it('bắt đầu và kết thúc đúng ở hai nơi, ở giữa thì cong khỏi đường thẳng', () => {
    expect(path[0]).toEqual([benThanh.lon, benThanh.lat]);
    expect(path.at(-1)).toEqual([landmark.lon, landmark.lat]);
    const [lon, lat] = path[32]!;
    const straight = {
      lat: (benThanh.lat + landmark.lat) / 2,
      lon: (benThanh.lon + landmark.lon) / 2,
    };
    expect(distanceKm({ lat, lon }, straight)).toBeGreaterThan(0.2);
  });

  it('cắt đường theo tỉ lệ, nội suy điểm cuối', () => {
    const line: [number, number][] = [
      [0, 0],
      [2, 0],
      [2, 2],
    ];
    expect(partialPath(line, 0)).toEqual([[0, 0]]);
    expect(partialPath(line, 0.75)).toEqual([
      [0, 0],
      [2, 0],
      [2, 1],
    ]);
    expect(partialPath(line, 1)).toEqual(line);
  });
});

describe('journeyAt', () => {
  it('dừng ở nơi đầu, đi, tới nơi kế, rồi kết thúc ở nơi cuối', () => {
    expect(journeyAt(0, 3)).toEqual({ reached: 0, progress: null, done: false });
    expect(journeyAt(2200, 3)).toEqual({ reached: 0, progress: 0.5, done: false });
    expect(journeyAt(3300, 3)).toEqual({ reached: 1, progress: null, done: false });
    expect(journeyAt(60_000, 3)).toEqual({ reached: 2, progress: null, done: true });
  });

  it('sổ nhiều nơi thì phát nhanh hơn, nhưng không quá 3 lần', () => {
    expect(journeyAt(61_300, 30).done).toBe(true);
    expect(journeyAt(61_300, 150).done).toBe(false);
  });
});

describe('journeyKm và journeySketch', () => {
  const market = { lat: 10.7686, lon: 106.6373 };

  it('tổng km là tổng từng chặng', () => {
    expect(journeyKm([benThanh, landmark, market])).toBeCloseTo(
      distanceKm(benThanh, landmark) + distanceKm(landmark, market),
      10,
    );
    expect(journeyKm([benThanh])).toBe(0);
  });

  it('mọi nét nằm trong khung đã chừa lề, bắc ở trên', () => {
    const sketch = journeySketch([benThanh, landmark, market], 560, 220, 28);
    expect(sketch.legs).toHaveLength(2);
    const numbers = sketch.legs.flatMap((d) =>
      d
        .slice(1)
        .split('L')
        .map((p) => p.split(' ').map(Number)),
    );
    for (const [x, y] of [...numbers, ...sketch.dots]) {
      expect(x).toBeGreaterThanOrEqual(27.9);
      expect(x).toBeLessThanOrEqual(532.1);
      expect(y).toBeGreaterThanOrEqual(27.9);
      expect(y).toBeLessThanOrEqual(192.1);
    }
    expect(sketch.dots[1]![1]).toBeLessThan(sketch.dots[0]![1]);
  });

  it('hai nơi trùng toạ độ: nằm giữa khung, không có NaN', () => {
    const sketch = journeySketch([benThanh, benThanh], 560, 220, 28);
    expect(sketch.dots).toEqual([
      [280, 110],
      [280, 110],
    ]);
    expect(sketch.legs.join()).not.toMatch(/NaN|Infinity/);
  });
});
