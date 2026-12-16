import {
  ITINERARY_NOTE_MAX,
  ITINERARY_QUANTITY_MAX,
  ITINERARY_STOPS_MAX,
  ITINERARY_TITLE_MAX,
  type ItineraryStopInput,
  type TripRequest,
} from '@atp/shared';
import { matchesQuery } from '@/lib/places/search';
import {
  CATEGORY_LABEL,
  type Category,
  DAYS,
  type MenuItem,
  type OpeningHours,
} from '@/lib/places/types';
import { weekdayName } from './request';

// Xếp lịch thủ công: các phép sửa một bản nháp trên trình duyệt. Bản nháp chỉ giữ id địa điểm,
// giờ, món và ghi chú; tên, giá, thời gian đi lại và vi phạm do api trả về
// (docs/contract/itineraries.md 4.1), không tính ở đây.

/** Một địa điểm trong danh sách chọn của màn xếp thủ công. */
export type PlannerPlace = {
  id: string;
  name: string;
  category: Category;
  district: string;
  typical_duration_min: number;
  /** Toạ độ, cho bản đồ lộ trình. */
  lat: number;
  lon: number;
  menu_items: MenuItem[];
  /** Giờ mở cửa theo thứ: điểm mới được đặt vào khung giờ nó mở. */
  opening_hours?: OpeningHours;
};

/** Một điểm dừng đang sửa. `key` chỉ để React phân biệt các dòng, không gửi đi. */
export type DraftStop = {
  key: string;
  placeId: string;
  start: string;
  end: string;
  items: { itemId: string; quantity: number }[];
  note: string;
};

/** Khoảng nghỉ mặc định giữa hai điểm khi thêm điểm mới, đủ cho phần lớn chặng trong nội thành. */
export const DEFAULT_GAP_MIN = 30;

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const LAST_MINUTE = 23 * 60 + 59;

export function toMinutes(time: string): number | null {
  if (!TIME.test(time)) return null;
  return Number(time.slice(0, 2)) * 60 + Number(time.slice(3));
}

export function toTime(minutes: number): string {
  const m = Math.min(Math.max(Math.round(minutes), 0), LAST_MINUTE);
  return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}

/** Theo giờ bắt đầu rồi giờ kết thúc; dòng chưa có giờ hợp lệ nằm cuối, giữ thứ tự cũ. */
export function sortStops(stops: DraftStop[]): DraftStop[] {
  const rank = (s: DraftStop) => [
    toMinutes(s.start) ?? Number.MAX_SAFE_INTEGER,
    toMinutes(s.end) ?? Number.MAX_SAFE_INTEGER,
  ];
  return stops
    .map((stop, index) => ({ stop, index, rank: rank(stop) }))
    .sort(
      (a, b) =>
        (a.rank[0] ?? 0) - (b.rank[0] ?? 0) ||
        (a.rank[1] ?? 0) - (b.rank[1] ?? 0) ||
        a.index - b.index,
    )
    .map((x) => x.stop);
}

/** Khoá thứ (`mon`…`sun`) của một ngày `YYYY-MM-DD`, tính bằng UTC; ngày sai dạng thì `null`. */
export function dayKey(day: string): (typeof DAYS)[number] | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (!m) return null;
  const date = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  if (date.getUTCMonth() !== Number(m[2]) - 1 || date.getUTCDate() !== Number(m[3])) return null;
  // getUTCDay: 0 là Chủ nhật; DAYS bắt đầu từ thứ Hai.
  return DAYS[(date.getUTCDay() + 6) % 7] ?? null;
}

/**
 * Giờ cho một điểm mới: sau điểm kết thúc muộn nhất một khoảng nghỉ (hoặc từ đầu chuyến), dài
 * bằng thời lượng thường gặp của địa điểm, không vượt quá 23:59. Biết các khung giờ mở cửa của
 * ngày đó thì dời tới khung đầu tiên còn chứa được điểm (một show 18:00–19:00 được đặt lúc
 * 18:00, không phải 08:00), và cắt ngắn cho vừa khung khi khung ngắn hơn thời lượng.
 */
export function nextSlot(
  stops: DraftStop[],
  tripStart: string,
  durationMin: number,
  open?: [string, string][],
): { start: string; end: string } {
  const ends = stops.flatMap((s) => toMinutes(s.end) ?? []);
  const from = ends.length > 0 ? Math.max(...ends) + DEFAULT_GAP_MIN : (toMinutes(tripStart) ?? 0);
  const length = Number.isFinite(durationMin) && durationMin > 0 ? durationMin : 60;
  const windows = (open ?? []).flatMap(([o, c]) => {
    const a = slotMinutes(o);
    const b = slotMinutes(c);
    return a === null || b === null ? [] : [[a, Math.min(b, LAST_MINUTE)] as const];
  });
  const fits = windows.find(([o, c]) => Math.max(from, o) + length <= c);
  const partly = windows.find(([o, c]) => Math.max(from, o) < c);
  const window = fits ?? partly;
  if (window) {
    const start = Math.max(from, window[0]);
    return { start: toTime(start), end: toTime(Math.min(start + length, window[1])) };
  }
  const start = Math.min(from, LAST_MINUTE - 1);
  return { start: toTime(start), end: toTime(Math.min(start + length, LAST_MINUTE)) };
}

/** Phút của một mốc giờ mở cửa; giờ quá 24 (`"26:00"`, đóng sau nửa đêm) vẫn đọc được. */
function slotMinutes(time: string): number | null {
  const m = /^(\d{2}):([0-5]\d)$/.exec(time);
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
}

export const canAddStop = (stops: DraftStop[]) => stops.length < ITINERARY_STOPS_MAX;

/** Thêm `place` vào cuối ngày. Đủ 12 điểm thì giữ nguyên. */
export function addStop(
  stops: DraftStop[],
  place: Pick<PlannerPlace, 'id' | 'typical_duration_min' | 'opening_hours'>,
  tripStart: string,
  key: string,
  /** Ngày của điểm (`YYYY-MM-DD`), để đặt điểm vào giờ mở cửa của thứ đó. */
  day?: string,
): DraftStop[] {
  if (!canAddStop(stops)) return stops;
  const weekday = day ? dayKey(day) : null;
  const open = weekday ? place.opening_hours?.[weekday] : undefined;
  const slot = nextSlot(stops, tripStart, place.typical_duration_min, open);
  return sortStops([...stops, { key, placeId: place.id, ...slot, items: [], note: '' }]);
}

/** Đặt số lượng một món của một điểm; 0 là bỏ món. Số lượng được kẹp trong 0 tới 20. */
export function setQuantity(stop: DraftStop, itemId: string, quantity: number): DraftStop {
  const q = Number.isFinite(quantity)
    ? Math.min(Math.max(Math.trunc(quantity), 0), ITINERARY_QUANTITY_MAX)
    : 0;
  const rest = stop.items.filter((i) => i.itemId !== itemId);
  return { ...stop, items: q > 0 ? [...rest, { itemId, quantity: q }] : rest };
}

export const quantityOf = (stop: DraftStop, itemId: string) =>
  stop.items.find((i) => i.itemId === itemId)?.quantity ?? 0;

/** Lỗi gõ của một dòng, hoặc `null` khi dòng gửi được. */
export function stopError(stop: DraftStop): string | null {
  const start = toMinutes(stop.start);
  const end = toMinutes(stop.end);
  if (start === null || end === null) return 'Chọn giờ đến và giờ đi.';
  if (end <= start) return 'Giờ đi phải sau giờ đến.';
  return null;
}

/** Câu báo điểm chưa chọn món nào, hoặc `null`. Lúc lưu, điểm như vậy là vi phạm `no-item`
 * (docs/contract/itineraries.md 3.2 "Món ở mỗi điểm"); `check` không báo luật này nên màn
 * xếp thủ công tự báo và không cho bấm Lưu. */
export function itemError(stop: DraftStop): string | null {
  return stop.items.some((i) => i.quantity > 0)
    ? null
    : 'Chọn ít nhất một món ở điểm này (vé vào cửa cũng là một món).';
}

/** Số điểm chưa chọn món trên mọi ngày của bản nháp. */
export const stopsWithoutItem = (days: DraftStop[][]) =>
  days.reduce((n, day) => n + day.filter((s) => itemError(s) !== null).length, 0);

/** Mọi ngày của bản nháp thành `days` của ItineraryInput (mục 3.2); `null` khi còn dòng sai. */
export function toDayInputs(days: DraftStop[][]): ItineraryStopInput[][] | null {
  const out: ItineraryStopInput[][] = [];
  for (const day of days) {
    const inputs = toStopInputs(day);
    if (!inputs) return null;
    out.push(inputs);
  }
  return out;
}

/** Bản nháp thành `stops` của ItineraryInput (mục 3.2); `null` khi còn dòng gõ sai. */
export function toStopInputs(stops: DraftStop[]): ItineraryStopInput[] | null {
  if (stops.some((s) => stopError(s) !== null)) return null;
  return sortStops(stops).map((s) => ({
    placeId: s.placeId,
    start: s.start,
    end: s.end,
    items: s.items.filter((i) => i.quantity > 0),
    note: s.note.trim().slice(0, ITINERARY_NOTE_MAX) || null,
  }));
}

/** Các điểm của một lịch có sẵn (lịch đã lưu, hay lịch Agent vừa dựng) thành bản nháp sửa được. */
export function draftFrom(
  stops: {
    placeId: string;
    start: string;
    end: string;
    items: { itemId: string; quantity: number }[];
    note?: string | null;
  }[],
  newKey: () => string,
): DraftStop[] {
  return stops.slice(0, ITINERARY_STOPS_MAX).map((s) => ({
    key: newKey(),
    placeId: s.placeId,
    start: s.start,
    end: s.end,
    items: s.items.map((i) => ({ itemId: i.itemId, quantity: i.quantity })),
    note: s.note ?? '',
  }));
}

/** Lỗi của phần "Chuyến đi" theo trường, hoặc `{}` khi gửi được. */
export function requestErrors(request: TripRequest): Partial<Record<string, string>> {
  const errors: Partial<Record<string, string>> = {};
  if (weekdayName(request.day) === null) errors.day = 'Chọn ngày đi.';
  if (!TIME.test(request.start)) errors.start = 'Chọn giờ bắt đầu.';
  if (!TIME.test(request.end)) errors.end = 'Chọn giờ kết thúc.';
  else if (TIME.test(request.start) && request.end <= request.start) {
    errors.end = 'Giờ kết thúc phải sau giờ bắt đầu.';
  }
  if (!Number.isInteger(request.people) || request.people < 1 || request.people > 20) {
    errors.people = 'Số người từ 1 tới 20.';
  }
  if (!Number.isSafeInteger(request.budgetPerPersonVnd) || request.budgetPerPersonVnd < 0) {
    errors.budget = 'Nhập trần chi mỗi người.';
  }
  return errors;
}

/** Tên gợi ý cho một lịch mới, trong giới hạn 80 ký tự. */
export function defaultTitle(day: string, dayCount = 1): string {
  const name = weekdayName(day);
  if (dayCount > 1) {
    return (name ? `Chuyến ${dayCount} ngày từ ${name} ${day}` : `Chuyến ${dayCount} ngày`).slice(
      0,
      ITINERARY_TITLE_MAX,
    );
  }
  return (name ? `Đi chơi ${name} ${day}` : 'Lịch đi chơi').slice(0, ITINERARY_TITLE_MAX);
}

/** Địa điểm khớp từ khoá (không dấu) và loại; từ khoá rỗng khớp tất cả. */
export function findPlaces<T extends Pick<PlannerPlace, 'name' | 'district' | 'category'>>(
  places: T[],
  query: string,
  category: Category | '',
): T[] {
  return places.filter(
    (p) =>
      (category === '' || p.category === category) &&
      matchesQuery(`${p.name} ${p.district} ${CATEGORY_LABEL[p.category] ?? ''}`, query),
  );
}

/** Mốc giờ mở cửa để hiện: giờ quá 24 (`"26:00"`) là giờ của hôm sau. */
function clock(time: string): string {
  const m = /^(\d{2}):(\d{2})$/.exec(time);
  if (!m) return time;
  const h = Number(m[1]);
  return h >= 24 ? `${String(h - 24).padStart(2, '0')}:${m[2]}` : time;
}

/**
 * Giờ mở cửa của một địa điểm vào ngày `day` (`YYYY-MM-DD`), cho danh sách chọn: "18:00–19:00",
 * "Mở cả ngày", hay đóng cửa. Không biết giờ hay ngày sai dạng thì `null`.
 */
export function openingLine(
  hours: OpeningHours | undefined,
  day: string,
): { open: boolean; text: string } | null {
  const weekday = dayKey(day);
  if (!hours || !weekday) return null;
  const slots = hours[weekday] ?? [];
  if (slots.length === 0) return { open: false, text: 'Đóng cửa' };
  const [first] = slots;
  if (
    slots.length === 1 &&
    first &&
    first[0] === '00:00' &&
    ['24:00', '23:59'].includes(first[1])
  ) {
    return { open: true, text: 'Mở cả ngày' };
  }
  return { open: true, text: slots.map(([o, c]) => `${o}–${clock(c)}`).join(', ') };
}
