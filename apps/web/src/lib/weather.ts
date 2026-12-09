import { Weather } from '@atp/shared';
import { ApiProblem, apiCall } from '@/lib/api';

// Dự báo thời tiết đi qua api Rust (docs/contract/weather.md); web không gọi thẳng Open-Meteo.

/** Chờ api tối đa 3 s để dải thời tiết không giữ trang Khám phá. */
const TIMEOUT_MS = 3000;

/** Dự báo 14 ngày của TP.HCM, hoặc `null` khi không lấy được vì bất kỳ lý do gì. */
export async function getWeather(): Promise<Weather | null> {
  try {
    return await apiCall('GET', '/weather', Weather, {
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
  } catch (e) {
    const what =
      e instanceof ApiProblem ? `${e.status} ${e.slug}` : e instanceof Error ? e.name : 'unknown';
    console.warn(`[weather] load forecast failed: ${what}`);
    return null;
  }
}

/** Hôm nay theo giờ TP.HCM, dạng `YYYY-MM-DD` như `day` của api. */
export function saigonToday(date: Date = new Date()): string {
  // `en-CA` viết ngày theo ISO: 2026-12-09.
  return new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Asia/Ho_Chi_Minh',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(date);
}
