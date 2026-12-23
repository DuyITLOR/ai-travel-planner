import { CompanionSearchQuery } from '@atp/shared';

/** `?q=` của trang. `active`: danh sách là kết quả tìm; `q` sai luật thì có `error` và vẫn là gợi ý. */
export type CompanionSearch = { q: string; active: boolean; error: string | null };

/** `?q=` của trang; lặp lại thì lấy giá trị cuối, như api (mục 4.6). Trống là không tìm. */
export function readSearch(raw: string | string[] | undefined): CompanionSearch {
  const q = (Array.isArray(raw) ? raw.at(-1) : raw)?.trim() ?? '';
  if (!q) return { q, active: false, error: null };
  const parsed = CompanionSearchQuery.safeParse(q);
  return parsed.success
    ? { q: parsed.data, active: true, error: null }
    : { q, active: false, error: parsed.error.issues[0]?.message ?? 'Tên cần tìm không hợp lệ.' };
}
