import { HealthResponse } from '@atp/shared';
import { apiCall } from '@/lib/api';

/** Chờ `/health` lâu nhất chừng này: footer không bao giờ làm chậm trang. */
export const VERSION_TIMEOUT_MS = 1500;
/** Đọc lại commit sau chừng này giây (bản deploy mới đổi commit). */
export const VERSION_REVALIDATE_S = 60;
const SHORT_COMMIT = 7;

/** Commit của api đang chạy, rút gọn, cho dòng "Phiên bản" ở footer; `null` khi không đọc được. */
export async function apiVersion(): Promise<string | null> {
  try {
    const health = await apiCall('GET', '/health', HealthResponse, {
      signal: AbortSignal.timeout(VERSION_TIMEOUT_MS),
      revalidate: VERSION_REVALIDATE_S,
    });
    const commit = health.commit.trim();
    return commit ? commit.slice(0, SHORT_COMMIT) : null;
  } catch {
    return null;
  }
}
