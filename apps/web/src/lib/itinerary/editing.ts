import { Itinerary, PLAN_SESSION_EDITS_MAX, type PlanSessionRef } from '@atp/shared';
import { ApiProblem } from '@/lib/api';

// Sửa cùng nhau và phiên lập lịch (docs/contract/itineraries.md 3.2 "Phiên lập lịch", 4.5, 4.8).

/**
 * Phiên lập lịch của màn tạo lịch mới: id api cấp lúc mở trang và số lần người dùng sửa bản nháp.
 * Không có id (mở phiên hỏng) thì lần lưu không gửi `session`: phiên không bao giờ làm hỏng việc
 * lập lịch.
 */
export class PlanSessionTracker {
  private id: string | null = null;
  private edits = 0;

  opened(id: string) {
    this.id = id;
    this.edits = 0;
  }

  /** Một lần sửa bản nháp: thêm, bớt, đổi giờ, đổi món, chọn lại điểm, dựng lại. */
  edit() {
    this.edits = Math.min(this.edits + 1, PLAN_SESSION_EDITS_MAX);
  }

  ref(): PlanSessionRef | undefined {
    return this.id ? { id: this.id, edits: this.edits } : undefined;
  }
}

/** Bản đang lưu mà `409 itinerary-conflict` gửi kèm (`current`); `null` với mọi lỗi khác. */
export function conflictOf(e: unknown): Itinerary | null {
  if (!(e instanceof ApiProblem) || e.slug !== 'itinerary-conflict') return null;
  const parsed = Itinerary.safeParse(e.extra.current);
  return parsed.success ? parsed.data : null;
}

const clock = new Intl.DateTimeFormat('vi-VN', {
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
  timeZone: 'Asia/Ho_Chi_Minh',
});

/** Câu cảnh báo khi người khác đã lưu bản mới trong lúc mình sửa. */
export function conflictMessage(current: Itinerary): string {
  const who = current.updatedBy?.displayName ?? 'Một thành viên khác';
  const version = current.version !== undefined ? ` (phiên bản ${current.version})` : '';
  const at = clock.format(new Date(current.updatedAt));
  return `${who} vừa lưu bản mới${version} lúc ${at}. Thay đổi của bạn chưa được lưu.`;
}
