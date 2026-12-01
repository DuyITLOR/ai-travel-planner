import type { Bounds, Point } from './map';

/** Điểm nằm trong khung `[[tây, nam], [đông, bắc]]`; điểm trên cạnh tính là trong. */
export function inBounds(point: Point, [[west, south], [east, north]]: Bounds): boolean {
  return point.lon >= west && point.lon <= east && point.lat >= south && point.lat <= north;
}
