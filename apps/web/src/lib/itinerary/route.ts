// Bản đồ lộ trình của một lịch: các điểm theo thứ tự đi, nối bằng đường bộ lấy từ
// `GET /directions` (docs/contract/directions.md), hay bằng đường thẳng khi chưa có hoặc không lấy
// được. Thời gian xe máy giữa hai điểm đã hiện trên dòng lịch.

/** Một điểm dừng trên bản đồ, `order` đếm từ 1 theo thứ tự trong ngày. */
export type RoutePoint = {
  order: number;
  placeId: string;
  name: string;
  start: string;
  end: string;
  lat: number;
  lon: number;
};

/** Lộ trình một ngày. `missing`: số điểm không có toạ độ, không vẽ được. */
export type RouteDay = { day: string; points: RoutePoint[]; missing: number };

type Stop = { placeId: string; name: string; start: string; end: string };
type Coords = { id: string; lat: number; lon: number };

/**
 * Ghép các điểm dừng của từng ngày với toạ độ của địa điểm. Điểm không có toạ độ hợp lệ thì bỏ
 * qua và đếm vào `missing`; số thứ tự vẫn theo lịch để khớp với danh sách bên cạnh.
 */
export function routeDays(days: { day: string; stops: Stop[] }[], places: Coords[]): RouteDay[] {
  const byId = new Map(places.map((p) => [p.id, p]));
  return days.map(({ day, stops }) => {
    const points: RoutePoint[] = [];
    let missing = 0;
    stops.forEach((s, i) => {
      const place = byId.get(s.placeId);
      if (!place || !validCoords(place.lat, place.lon)) {
        missing += 1;
        return;
      }
      points.push({
        order: i + 1,
        placeId: s.placeId,
        name: s.name,
        start: s.start,
        end: s.end,
        lat: place.lat,
        lon: place.lon,
      });
    });
    return { day, points, missing };
  });
}

/**
 * Dãy id để hỏi đường đi: id của các điểm vẽ được, theo thứ tự, gộp các id trùng liền nhau. Bỏ một
 * điểm thiếu toạ độ có thể làm A, X, A thành A, A, mà contract không nhận hai id liền nhau trùng.
 */
export function routePlaceIds(points: Pick<RoutePoint, 'placeId'>[]): string[] {
  const ids: string[] = [];
  for (const { placeId } of points) {
    if (ids.at(-1) !== placeId) ids.push(placeId);
  }
  return ids;
}

function validCoords(lat: number, lon: number): boolean {
  return (
    Number.isFinite(lat) &&
    Number.isFinite(lon) &&
    Math.abs(lat) <= 90 &&
    Math.abs(lon) <= 180 &&
    !(lat === 0 && lon === 0)
  );
}

/** Khung [tây nam, đông bắc] bao mọi điểm, hoặc `null` khi không có điểm nào. */
export function routeBounds(
  points: Pick<RoutePoint, 'lat' | 'lon'>[],
): [[number, number], [number, number]] | null {
  const first = points[0];
  if (!first) return null;
  let [w, s, e, n] = [first.lon, first.lat, first.lon, first.lat];
  for (const p of points) {
    w = Math.min(w, p.lon);
    e = Math.max(e, p.lon);
    s = Math.min(s, p.lat);
    n = Math.max(n, p.lat);
  }
  return [
    [w, s],
    [e, n],
  ];
}
