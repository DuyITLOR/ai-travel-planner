import { ADMIN_LOG_LEVELS, type AdminLogLevel } from '@atp/shared';

// Trang dòng log của api (docs/contract/admin.md 5.18): đọc query của trang, dựng query cho api.

/** Mục 1 của admin.md: id là UUID dạng 36 ký tự có gạch nối. */
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export type LogSearch = { id?: string; level?: AdminLogLevel };

/** Query của trang: `id` đã bỏ khoảng trắng, `invalid` khi có mà không phải UUID; `level` lạ bị bỏ. */
export function parseLogSearch(params: { id?: unknown; level?: unknown }): {
  search: LogSearch;
  query: string;
  invalid: boolean;
} {
  const query = typeof params.id === 'string' ? params.id.trim() : '';
  const invalid = query !== '' && !UUID.test(query);
  const level = ADMIN_LOG_LEVELS.find((l) => l === params.level);
  const search: LogSearch = {};
  if (query !== '' && !invalid) search.id = query.toLowerCase();
  if (level) search.level = level;
  return { search, query, invalid };
}

/** `?id=…&level=…` cho `GET /admin/logs`, rỗng khi không có gì. */
export function adminLogsQuery(search: LogSearch): string {
  const q = new URLSearchParams();
  if (search.id) q.set('id', search.id);
  if (search.level) q.set('level', search.level);
  const text = q.toString();
  return text ? `?${text}` : '';
}

/** Giá trị một trường của dòng log, như trên stdout. */
export function fieldText(value: unknown): string {
  return typeof value === 'string' ? value : JSON.stringify(value);
}
