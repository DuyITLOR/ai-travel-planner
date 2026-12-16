import { AGENT_MESSAGE_MAX, ITINERARY_DAYS_MAX } from '@atp/shared';

// Luồng Lịch trình (artboard W07): form thay cho lời nhắn tự do. Api chỉ nhận lời nhắn
// (docs/contract/agent.md 4.1), nên form được viết thành một tin đủ ngày, giờ, số người, mức chi.

export const PEOPLE_MAX = 20;
export const ORIGIN_MAX = 120;
/** Như giới hạn `interests` của TripRequest (docs/contract/agent.md mục 3). */
export const INTERESTS_MAX = 10;
/** Như `days` của docs/contract/itineraries.md mục 3.2. */
export const DAYS_MAX = ITINERARY_DAYS_MAX;

export type ItineraryInput = {
  /** `YYYY-MM-DD`, giờ TP.HCM. */
  day: string;
  /** `HH:MM`. */
  start: string;
  end: string;
  origin: string;
  people: number;
  /** Tổng tiền cả nhóm cho ngày này, số nguyên VND. */
  budgetTotalVnd: number;
  /** Nhãn sở thích tiếng Việt người dùng chọn trong form. */
  interests: string[];
  /**
   * Chuyến nhiều ngày: Agent lập từng ngày một. `dayIndex` từ 0; `avoid` là tên các điểm đã có ở
   * những ngày trước, để Agent không đề xuất lại.
   */
  trip?: { dayIndex: number; dayCount: number; avoid: string[] };
};

const WEEKDAYS = ['Chủ nhật', 'Thứ Hai', 'Thứ Ba', 'Thứ Tư', 'Thứ Năm', 'Thứ Sáu', 'Thứ Bảy'];
const money = new Intl.NumberFormat('vi-VN');

/** Thứ của một ngày `YYYY-MM-DD`; tính bằng UTC để không lệch theo múi giờ của máy. */
export function weekdayName(day: string): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const date = new Date(Date.UTC(y, mo - 1, d));
  // 2026-02-31 không phải một ngày: Date tự dời sang tháng 3.
  if (date.getUTCMonth() !== mo - 1 || date.getUTCDate() !== d) return null;
  return WEEKDAYS[date.getUTCDay()] ?? null;
}

/** Ngày `YYYY-MM-DD` sau `day` `n` ngày, tính bằng UTC; `day` sai dạng thì trả nguyên. */
export function addDays(day: string, n: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (!m || weekdayName(day) === null) return day;
  const date = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]) + n));
  return date.toISOString().slice(0, 10);
}

/** Phần tiền cho một ngày: chia đều số còn lại cho số ngày còn lại, làm tròn xuống tới đồng. */
export function evenShare(remainingVnd: number, daysLeft: number): number {
  if (!Number.isInteger(daysLeft) || daysLeft < 1) return 0;
  return Math.floor(Math.max(0, remainingVnd) / daysLeft);
}

/** Ô tiền chỉ giữ chữ số; trả số nguyên VND (rỗng là 0), tối đa 12 chữ số. */
export function parseVnd(text: string): number {
  const digits = text.replace(/\D/g, '').slice(0, 12);
  return digits ? Number(digits) : 0;
}

/** Mức chi mỗi người: chia đều tổng tiền, làm tròn xuống tới đồng. */
export function perPersonVnd(budgetTotalVnd: number, people: number): number {
  if (!Number.isInteger(people) || people < 1) return 0;
  return Math.floor(budgetTotalVnd / people);
}

/**
 * Hai trường nhóm của TripRequest (docs/contract/agent.md mục 3): tổng của nhóm khi đi từ 2 người,
 * và mức trần thấp nhất mà một thành viên đặt. Lịch chung một giá cho mọi người nên chỉ mức trần
 * thấp nhất quyết định; server kiểm tra cả hai, client không tự so tiền.
 */
export function groupFields(
  people: number,
  budgetTotalVnd: number,
  lowestCapVnd: number,
): { groupBudgetVnd?: number; memberCapsVnd?: number[] } {
  if (!Number.isInteger(people) || people < 2) return {};
  return {
    ...(budgetTotalVnd > 0 ? { groupBudgetVnd: budgetTotalVnd } : {}),
    ...(lowestCapVnd > 0 ? { memberCapsVnd: [lowestCapVnd] } : {}),
  };
}

/**
 * Nhóm gửi kèm lượt Agent (`tripId`, docs/contract/agent.md mục 3 "Lượt có nhóm"): chỉ khi form chọn
 * "Cả nhóm" và đã có một nhóm được chọn. Khi đó server lấy số người, tổng tiền và các cap từ nhóm,
 * không từ tin nhắn hay form; đi một mình thì không gửi nhóm nào.
 */
export function agentTripId(who: 'solo' | 'group', tripId: string | null): string | null {
  return who === 'group' && tripId ? tripId : null;
}

/** Lỗi của form theo trường, hoặc `{}` khi gửi được. */
export function validate(input: ItineraryInput, today: string): Partial<Record<string, string>> {
  const errors: Partial<Record<string, string>> = {};
  if (weekdayName(input.day) === null) errors.day = 'Chọn ngày đi.';
  else if (input.day < today) errors.day = 'Ngày đi không được ở quá khứ.';
  const time = /^([01]\d|2[0-3]):[0-5]\d$/;
  if (!time.test(input.start)) errors.start = 'Chọn giờ bắt đầu.';
  if (!time.test(input.end)) errors.end = 'Chọn giờ kết thúc.';
  else if (time.test(input.start) && input.end <= input.start) {
    errors.end = 'Giờ kết thúc phải sau giờ bắt đầu.';
  }
  if (!Number.isInteger(input.people) || input.people < 1 || input.people > PEOPLE_MAX) {
    errors.people = `Số người từ 1 tới ${PEOPLE_MAX}.`;
  }
  if (perPersonVnd(input.budgetTotalVnd, input.people) < 1) {
    errors.budget =
      (input.trip?.dayCount ?? 1) > 1
        ? 'Nhập số tiền cho cả chuyến.'
        : 'Nhập số tiền cho ngày này.';
  }
  // Thiếu sở thích thì Agent hỏi lại thay vì đề xuất điểm.
  const days = input.trip?.dayCount ?? 1;
  if (!Number.isInteger(days) || days < 1 || days > DAYS_MAX) {
    errors.days = `Chuyến đi từ 1 tới ${DAYS_MAX} ngày.`;
  }
  if (input.interests.length < 1 || input.interests.length > INTERESTS_MAX) {
    errors.interests = `Chọn từ 1 tới ${INTERESTS_MAX} sở thích.`;
  }
  return errors;
}

/** Bỏ ký tự điều khiển và gộp khoảng trắng: địa chỉ người dùng gõ nằm trên một dòng của tin. */
function oneLine(text: string, max: number): string {
  const clean = [...text].map((ch) => (ch.charCodeAt(0) < 0x20 ? ' ' : ch)).join('');
  return clean.replace(/\s+/g, ' ').trim().slice(0, max);
}

/** Tin gửi `POST /agent/suggest` thay cho lời nhắn tự do; luôn trong giới hạn 2000 ký tự. */
export function requestMessage(input: ItineraryInput): string {
  const dayName = weekdayName(input.day);
  const each = perPersonVnd(input.budgetTotalVnd, input.people);
  const parts = [
    `Lập lịch đi chơi TP.HCM ngày ${input.day}${dayName ? ` (${dayName})` : ''}, từ ${input.start} đến ${input.end}, ${input.people} người, mỗi người chi tối đa ${money.format(each)}đ.`,
  ];
  const origin = oneLine(input.origin, ORIGIN_MAX);
  if (origin) parts.push(`Xuất phát từ: ${origin}.`);
  const interests = input.interests
    .map((i) => oneLine(i, 40))
    .filter(Boolean)
    .slice(0, INTERESTS_MAX);
  if (interests.length > 0) parts.push(`Sở thích: ${interests.join(', ')}.`);
  const trip = input.trip;
  if (trip && trip.dayCount > 1) {
    parts.splice(
      1,
      0,
      `Đây là ngày ${trip.dayIndex + 1}/${trip.dayCount} của một chuyến nhiều ngày.`,
    );
    // Đặt cuối: tin quá dài thì phần bị cắt là danh sách này, không phải yêu cầu.
    const avoid = trip.avoid.map((n) => oneLine(n, 60)).filter(Boolean);
    if (avoid.length > 0) {
      parts.push(`Các ngày trước đã đi: ${avoid.join(', ')}. Đừng đề xuất lại những điểm này.`);
    }
  }
  return parts.join(' ').slice(0, AGENT_MESSAGE_MAX);
}

/**
 * TripRequest của màn xếp tay khi lịch lập cho một nhóm: như server sẽ làm lúc lưu
 * (docs/contract/itineraries.md 3.2 "Lưu vào nhóm"), số người là số thành viên, tổng và cap thấp
 * nhất là của nhóm. Trần của riêng lịch là phần chia đều, không quá cap thấp nhất.
 */
export function groupRequest<R extends { people: number; budgetPerPersonVnd: number }>(
  request: R,
  group: { memberCount: number; budgetVnd: number; lowestCapVnd: number | null },
): R & { groupBudgetVnd?: number; memberCapsVnd?: number[] } {
  const people = group.memberCount;
  const each = perPersonVnd(group.budgetVnd, people);
  const cap = group.lowestCapVnd;
  return {
    ...request,
    people,
    budgetPerPersonVnd: cap === null ? each : Math.min(each, cap),
    ...groupFields(people, group.budgetVnd, cap ?? 0),
  };
}
