import { WizardResume } from '@atp/shared';

// Kết quả Agent gần nhất của luồng Lịch trình: danh sách điểm đã chấm (và lịch đã dựng, nếu có).
// Bấm "Sửa yêu cầu" hay rời trang rồi quay lại vẫn mở lại được nó, không phải chờ Agent chạy lại.
// Chỉ giữ trong sessionStorage của tab: không có gì ở đây được lưu hay chia sẻ (brief mục 3).

/** Thiếu `values.days` là chuyến 1 ngày; thiếu `done` là chưa chốt ngày nào. */
export type Resume = WizardResume;

const KEY = 'atp:itinerary:resume:v1';

/** Bản đã giữ, hoặc `null` khi không có, hỏng, hay storage bị chặn. */
export function loadResume(storage: Storage | undefined): Resume | null {
  try {
    const raw = storage?.getItem(KEY);
    if (!raw) return null;
    const parsed = WizardResume.safeParse(JSON.parse(raw));
    return parsed.success ? parsed.data : null;
  } catch {
    return null;
  }
}

/** Giữ `resume`, hoặc xoá khi `null`. Storage đầy hay bị chặn thì thôi: chỉ là tiện lợi. */
export function saveResume(storage: Storage | undefined, resume: Resume | null): void {
  try {
    if (resume) storage?.setItem(KEY, JSON.stringify(resume));
    else storage?.removeItem(KEY);
  } catch {
    // Bỏ qua: trang vẫn chạy đúng, chỉ không nhớ được qua lần tải lại.
  }
}

/** Form có đúng như lúc Agent chấm điểm không: giống thì dùng lại kết quả, khỏi gọi Agent. */
export function sameRequest(a: Resume['values'], b: Resume['values']): boolean {
  const key = (v: Resume['values']) =>
    JSON.stringify({
      day: v.day,
      days: v.days ?? 1,
      start: v.start,
      end: v.end,
      origin: v.origin.trim(),
      people: v.who === 'solo' ? 1 : v.groupSize,
      budgetTotalVnd: v.budgetTotalVnd,
      lowestCapVnd: v.who === 'solo' ? 0 : v.lowestCapVnd,
      interests: [...v.interests].sort(),
    });
  return key(a) === key(b);
}
