/** Khoảng cách từ vị trí thật tới mỗi ghim khi xếp các điểm trùng toạ độ (mét, ~25 px ở zoom 16). */
export const SPREAD_METERS = 30;

const METERS_PER_DEGREE_LAT = 111_320;

/**
 * Các điểm trùng đúng một toạ độ (rạp trong trung tâm thương mại, hai quán cùng một con phố) xếp
 * thành vòng quanh vị trí thật, như Google Maps, để mỗi điểm có ghim riêng bấm được. Điểm không
 * trùng giữ nguyên; thứ tự và các trường khác không đổi.
 */
export function spreadDuplicates<T extends { lat: number; lon: number }>(points: T[]): T[] {
  const groups = new Map<string, number[]>();
  points.forEach((p, i) => {
    const key = `${p.lat},${p.lon}`;
    groups.set(key, [...(groups.get(key) ?? []), i]);
  });

  const out = [...points];
  for (const members of groups.values()) {
    if (members.length < 2) continue;
    members.forEach((index, j) => {
      const p = points[index];
      if (!p) return;
      const angle = (2 * Math.PI * j) / members.length;
      const north = Math.cos(angle) * SPREAD_METERS;
      const east = Math.sin(angle) * SPREAD_METERS;
      const metersPerDegreeLon = METERS_PER_DEGREE_LAT * Math.cos((p.lat * Math.PI) / 180);
      out[index] = {
        ...p,
        lat: p.lat + north / METERS_PER_DEGREE_LAT,
        lon: p.lon + east / metersPerDegreeLon,
      };
    });
  }
  return out;
}
