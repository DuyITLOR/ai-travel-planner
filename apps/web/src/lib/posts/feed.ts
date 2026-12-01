/** Bộ lọc bảng tin, đọc từ `?filter=`. */
export const FEED_FILTERS = ['all', 'photos', 'promo', 'mine'] as const;
export type FeedFilter = (typeof FEED_FILTERS)[number];

export const FEED_FILTER_LABEL: Record<FeedFilter, string> = {
  all: 'Tất cả',
  photos: 'Có ảnh',
  promo: 'Quảng bá',
  mine: 'Bài của tôi',
};

/** Giá trị lạ, hoặc "mine" khi chưa đăng nhập, quay về "all". */
export function parseFeedFilter(value: unknown, signedIn: boolean): FeedFilter {
  const v = Array.isArray(value) ? value[0] : value;
  if (typeof v !== 'string' || !(FEED_FILTERS as readonly string[]).includes(v)) return 'all';
  if (v === 'mine' && !signedIn) return 'all';
  return v as FeedFilter;
}

// Dạng timestamptz PostgREST trả về, vd. "2026-12-01T10:00:00.123456+00:00".
const ISO_TIMESTAMP = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,6})?(Z|[+-]\d{2}:\d{2})$/;

/**
 * Con trỏ phân trang `?before=`. Chỉ nhận đúng dạng ISO có múi giờ; giá trị khác
 * (vd. "2026") bị bỏ qua thay vì gửi xuống Postgres và làm trang lỗi 500.
 */
export function parseCursor(value: unknown): string | undefined {
  const v = Array.isArray(value) ? value[0] : value;
  if (typeof v !== 'string' || !ISO_TIMESTAMP.test(v)) return undefined;
  return Number.isNaN(Date.parse(v)) ? undefined : v;
}

/** URL bảng tin giữ bộ lọc; "all" thì không ghi vào URL. */
export function feedHref(filter: FeedFilter, before?: string): string {
  const qs = new URLSearchParams();
  if (filter !== 'all') qs.set('filter', filter);
  if (before) qs.set('before', before);
  const s = qs.toString();
  return s ? `/community?${s}` : '/community';
}

/** Đếm số bài gắn mỗi địa điểm, nhiều nhất trước; hoà thì theo id cho ổn định. */
export function topPlaceIds(
  placeIds: (string | null)[],
  limit: number,
): { id: string; count: number }[] {
  const count = new Map<string, number>();
  for (const id of placeIds) if (id) count.set(id, (count.get(id) ?? 0) + 1);
  return [...count.entries()]
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .slice(0, limit)
    .map(([id, n]) => ({ id, count: n }));
}
