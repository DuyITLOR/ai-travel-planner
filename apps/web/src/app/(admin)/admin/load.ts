import { notFound, unstable_rethrow } from 'next/navigation';
import { ApiProblem } from '@/lib/admin/api';
import { fetchMe } from '@/lib/posts/api';

const dateTime = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  hour: '2-digit',
  minute: '2-digit',
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
});

/** Thời điểm UTC của api, hiện theo giờ Việt Nam. */
export function formatTime(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : dateTime.format(d);
}

/**
 * Dữ liệu của một trang admin. `not-admin` (quyền vừa bị gỡ) thành 404 như layout; lỗi khác trả
 * `null` để trang hiện một dòng báo thay vì trang lỗi.
 */
export async function load<T>(what: string, p: Promise<T>): Promise<T | null> {
  try {
    return await p;
  } catch (e) {
    // Lỗi nội bộ của Next (trang động, notFound) phải đi tiếp, không bị nuốt ở đây.
    unstable_rethrow(e);
    if (e instanceof ApiProblem && e.slug === 'not-admin') notFound();
    const why = e instanceof ApiProblem ? `${e.status} ${e.slug}` : String(e);
    console.warn(`[admin] loading ${what} failed: ${why}`);
    return null;
  }
}

/**
 * Người gọi là admin, không chỉ observer (docs/contract/admin.md: observer chỉ đọc 5.13–5.18). `fetchMe`
 * được cache trong một request, nên layout và trang chỉ gọi `/me` một lần.
 */
export async function isAdminCaller(): Promise<boolean> {
  const me = await fetchMe().catch((e: unknown) => {
    unstable_rethrow(e);
    return null;
  });
  return me?.isAdmin ?? false;
}

/** Trang chỉ admin: observer nhận 404 như layout, giống `403 not-admin` của api. */
export async function requireAdmin(): Promise<void> {
  if (!(await isAdminCaller())) notFound();
}

export const LOAD_FAILED = 'Không tải được dữ liệu lúc này. Thử tải lại trang sau ít phút.';
