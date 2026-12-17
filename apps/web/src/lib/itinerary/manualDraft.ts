import { ITINERARY_DAYS_MAX, ITINERARY_STOPS_MAX, TripRequest } from '@atp/shared';
import type { DraftStop } from './manual';

// Lịch đang xếp tay dở của luồng Lịch trình. Bấm "Sửa yêu cầu" để đổi ngân sách hay giờ, hoặc sang
// trang nhóm rồi quay lại, vẫn mở lại đúng các điểm đã xếp. Chỉ giữ trong sessionStorage của tab,
// như kết quả Agent (resume.ts): không có gì ở đây được lưu lên server.

export type ManualDraft = {
  title: string;
  origin: string | null;
  request: TripRequest;
  days: DraftStop[][];
  activeDay: number;
};

const KEY = 'atp:itinerary:manual:v1';

const isText = (v: unknown): v is string => typeof v === 'string';

function isStop(v: unknown): v is DraftStop {
  if (typeof v !== 'object' || v === null) return false;
  const s = v as Record<string, unknown>;
  return (
    isText(s.key) &&
    isText(s.placeId) &&
    isText(s.start) &&
    isText(s.end) &&
    isText(s.note) &&
    Array.isArray(s.items) &&
    s.items.every(
      (i: unknown) =>
        typeof i === 'object' &&
        i !== null &&
        isText((i as Record<string, unknown>).itemId) &&
        Number.isInteger((i as Record<string, unknown>).quantity),
    )
  );
}

/** Bản đang xếp, hoặc `null` khi không có, hỏng, hay storage bị chặn. */
export function loadManualDraft(storage: Storage | undefined): ManualDraft | null {
  try {
    const raw = storage?.getItem(KEY);
    if (!raw) return null;
    const v: unknown = JSON.parse(raw);
    if (typeof v !== 'object' || v === null) return null;
    const d = v as Record<string, unknown>;
    const request = TripRequest.safeParse(d.request);
    const days = d.days;
    if (
      !request.success ||
      !isText(d.title) ||
      !(d.origin === null || isText(d.origin)) ||
      !Array.isArray(days) ||
      days.length < 1 ||
      days.length > ITINERARY_DAYS_MAX ||
      !days.every(
        (day: unknown) =>
          Array.isArray(day) && day.length <= ITINERARY_STOPS_MAX && day.every(isStop),
      )
    ) {
      return null;
    }
    const active = Number.isInteger(d.activeDay) ? Number(d.activeDay) : 0;
    return {
      title: d.title,
      origin: d.origin,
      request: request.data,
      days: days as DraftStop[][],
      activeDay: Math.min(Math.max(active, 0), days.length - 1),
    };
  } catch {
    return null;
  }
}

/** Giữ `draft`, hoặc xoá khi `null`. Storage đầy hay bị chặn thì thôi: chỉ là tiện lợi. */
export function saveManualDraft(storage: Storage | undefined, draft: ManualDraft | null): void {
  try {
    if (draft) storage?.setItem(KEY, JSON.stringify(draft));
    else storage?.removeItem(KEY);
  } catch {
    // Bỏ qua: trang vẫn chạy đúng, chỉ không nhớ được qua lần tải lại.
  }
}

/** Số điểm của cả bản đang xếp. */
export const draftStopCount = (draft: ManualDraft) => draft.days.reduce((n, d) => n + d.length, 0);
