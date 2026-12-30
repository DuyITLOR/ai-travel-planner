// Phần tính toán của "Xem lại hành trình": không đụng tới bản đồ hay DOM.

export type LonLat = [number, number];
type Point = { lat: number; lon: number };

const EARTH_RADIUS_KM = 6371;
const ARC_STEPS = 64;
/** Độ cong của đường bay, theo phần độ dài chặng. */
const ARC_BEND = 0.2;

const INTRO_MS = 1200;
const TRAVEL_MS = 2000;
const DWELL_MS = 1200;
/** Sổ có nhiều nơi thì mỗi chặng nhanh lên, để cả hành trình dài cỡ một phút. */
const MAX_LEGS_MS = 60_000;
const MIN_SPEED = 1;
const MAX_SPEED = 3;

const radians = (degrees: number) => (degrees * Math.PI) / 180;

/** Khoảng cách đường chim bay (haversine), km. */
export function distanceKm(a: Point, b: Point): number {
  const h =
    Math.sin(radians(b.lat - a.lat) / 2) ** 2 +
    Math.cos(radians(a.lat)) * Math.cos(radians(b.lat)) * Math.sin(radians(b.lon - a.lon) / 2) ** 2;
  return 2 * EARTH_RADIUS_KM * Math.asin(Math.min(1, Math.sqrt(h)));
}

/** "850 m" khi dưới 1 km, còn lại "2,3 km". */
export function distanceLabel(km: number): string {
  const meters = Math.round(km * 100) * 10;
  if (meters < 1000) return `${meters} m`;
  return `${km.toLocaleString('vi-VN', { maximumFractionDigits: 1 })} km`;
}

/** Đường cong từ `a` tới `b` (Bézier bậc hai), luôn đi qua đúng hai đầu. */
export function arcPath(a: Point, b: Point): LonLat[] {
  // Kinh độ co lại theo vĩ độ, nên tính vuông góc trên mặt phẳng đã co.
  const shrink = Math.cos(radians((a.lat + b.lat) / 2));
  const dx = (b.lon - a.lon) * shrink;
  const dy = b.lat - a.lat;
  const midLon = (a.lon + b.lon) / 2 - (dy * ARC_BEND) / shrink;
  const midLat = (a.lat + b.lat) / 2 + dx * ARC_BEND;
  return Array.from({ length: ARC_STEPS + 1 }, (_, i): LonLat => {
    const t = i / ARC_STEPS;
    const u = 1 - t;
    return [
      u * u * a.lon + 2 * u * t * midLon + t * t * b.lon,
      u * u * a.lat + 2 * u * t * midLat + t * t * b.lat,
    ];
  });
}

/** Màu các chặng, xoay vòng: hai chặng liền nhau luôn khác màu trên nền tối. */
const LEG_COLORS = [
  '#6cc4ff',
  '#ffb454',
  '#4fd1a5',
  '#ff7eb6',
  '#ffe066',
  '#b794ff',
  '#ff8a65',
  '#a3e635',
];
export const legColor = (leg: number) => LEG_COLORS[Math.max(0, leg) % LEG_COLORS.length]!;

/** Tổng đường chim bay qua các nơi, theo thứ tự. */
export function journeyKm(stops: Point[]): number {
  return stops.slice(1).reduce((sum, stop, i) => sum + distanceKm(stops[i]!, stop), 0);
}

/**
 * Hình thu nhỏ của hành trình cho SVG `width`×`height`: `d` của từng chặng và vị trí từng nơi. Giữ
 * đúng tỉ lệ, canh giữa, chừa `pad` mỗi bên.
 */
export function journeySketch(stops: Point[], width: number, height: number, pad: number) {
  const shrink = Math.cos(radians(stops[0]?.lat ?? 0));
  const flat = ([lon, lat]: LonLat): LonLat => [lon * shrink, -lat];
  const legs = stops.slice(1).map((to, i) => arcPath(stops[i]!, to).map(flat));
  const dots = stops.map((s) => flat([s.lon, s.lat]));
  const all = [...dots, ...legs.flat()];
  const xs = all.map((p) => p[0]);
  const ys = all.map((p) => p[1]);
  const [left, right] = [Math.min(...xs), Math.max(...xs)];
  const [top, bottom] = [Math.min(...ys), Math.max(...ys)];
  // Mọi nơi trùng toạ độ thì khung rộng 0: chỉ canh giữa, không phóng.
  const fit = Math.min(
    (width - 2 * pad) / (right - left || Infinity),
    (height - 2 * pad) / (bottom - top || Infinity),
  );
  const scale = fit > 0 && Number.isFinite(fit) ? fit : 1;
  const place = ([x, y]: LonLat): LonLat => [
    Math.round((width / 2 + (x - (left + right) / 2) * scale) * 10) / 10,
    Math.round((height / 2 + (y - (top + bottom) / 2) * scale) * 10) / 10,
  ];
  return {
    legs: legs.map((leg) => `M${leg.map((p) => place(p).join(' ')).join('L')}`),
    dots: dots.map(place),
  };
}

/** Phần đầu của đường, tới tỉ lệ `t` (0–1); điểm cuối được nội suy để đầu nét chạy mượt. */
export function partialPath(path: LonLat[], t: number): LonLat[] {
  const position = Math.max(0, Math.min(1, t)) * (path.length - 1);
  const whole = Math.floor(position);
  const from = path[whole];
  const to = path[whole + 1];
  const head = path.slice(0, whole + 1);
  if (!from || !to || position === whole) return head;
  const rest = position - whole;
  return [...head, [from[0] + (to[0] - from[0]) * rest, from[1] + (to[1] - from[1]) * rest]];
}

export type JourneyFrame = {
  /** Vị trí của nơi gần nhất đã tới (0 là nơi đầu tiên). */
  reached: number;
  /** Phần đã đi của chặng kế tiếp, đã làm mềm (0–1); `null` khi đang dừng ở một nơi. */
  progress: number | null;
  done: boolean;
};

const easeInOut = (t: number) => (t < 0.5 ? 2 * t * t : 1 - (2 - 2 * t) ** 2 / 2);

/** Hành trình đang ở đâu sau `elapsed` ms phát, với `stops` nơi. */
export function journeyAt(elapsed: number, stops: number): JourneyFrame {
  const legs = Math.max(0, stops - 1);
  const speed = Math.min(
    MAX_SPEED,
    Math.max(MIN_SPEED, (legs * (TRAVEL_MS + DWELL_MS)) / MAX_LEGS_MS),
  );
  const travel = TRAVEL_MS / speed;
  const leg = travel + DWELL_MS / speed;
  const time = elapsed - INTRO_MS;
  if (time < 0) return { reached: 0, progress: null, done: false };
  const index = Math.floor(time / leg);
  if (index >= legs) return { reached: legs, progress: null, done: true };
  const within = time - index * leg;
  if (within >= travel) return { reached: index + 1, progress: null, done: false };
  return { reached: index, progress: easeInOut(within / travel), done: false };
}
