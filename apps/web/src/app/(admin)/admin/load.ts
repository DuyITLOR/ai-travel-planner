import { notFound, unstable_rethrow } from 'next/navigation';
import { ApiProblem } from '@/lib/admin/api';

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

export const LOAD_FAILED = 'Không tải được dữ liệu lúc này. Thử tải lại trang sau ít phút.';
