export type Point = { lat: number; lon: number };
/** `[[minLon, minLat], [maxLon, maxLat]]`, thứ tự MapLibre nhận trong `fitBounds`. */
export type Bounds = [[number, number], [number, number]];

/** Nửa cạnh khung quanh một điểm (độ, khoảng 550 m). */
const SINGLE_POINT_HALF_SPAN = 0.005;

function quantile(sorted: number[], q: number): number {
  const i = (sorted.length - 1) * q;
  const lo = Math.floor(i);
  const hi = Math.ceil(i);
  return (sorted[lo] ?? 0) + ((sorted[hi] ?? 0) - (sorted[lo] ?? 0)) * (i - lo);
}

/** Khoảng [min, max] theo phân vị 10–90, nới ra 60% mỗi bên nhưng không quá giá trị thật. */
function robustRange(values: number[]): [number, number] {
  const s = [...values].sort((a, b) => a - b);
  const lo = quantile(s, 0.1);
  const hi = quantile(s, 0.9);
  const pad = (hi - lo) * 0.6 || SINGLE_POINT_HALF_SPAN;
  const min = Math.max(s[0] ?? lo, lo - pad);
  const max = Math.min(s[s.length - 1] ?? hi, hi + pad);
  if (max - min > 0) return [min, max];
  return [min - SINGLE_POINT_HALF_SPAN, max + SINGLE_POINT_HALF_SPAN];
}

/**
 * Khung nhìn ban đầu của bản đồ: bám vùng tập trung các điểm để vài điểm ở xa (Củ Chi,
 * Cần Giờ) không kéo bản đồ zoom ra cả thành phố; điểm ngoài khung vẫn có ghim, chỉ cần kéo.
 */
export function focusBounds(points: Point[]): Bounds | null {
  if (points.length === 0) return null;
  const [minLat, maxLat] = robustRange(points.map((p) => p.lat));
  const [minLon, maxLon] = robustRange(points.map((p) => p.lon));
  return [
    [minLon, minLat],
    [maxLon, maxLat],
  ];
}
