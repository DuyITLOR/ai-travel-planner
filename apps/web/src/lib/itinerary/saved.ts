import { Itinerary, ItineraryList } from '@atp/shared';
import { ApiProblem, apiCall } from '@/lib/api-server';

// Đọc lịch trình đã lưu ở server (docs/contract/itineraries.md 4.3, 4.4), kèm token của phiên.

/** Các lịch của người đang đăng nhập, sửa gần nhất trước. */
export async function fetchItineraries() {
  return (await apiCall('GET', '/itineraries', ItineraryList)).itineraries;
}

/** Một lịch của người đang đăng nhập; `null` khi không có hoặc là của người khác. */
export async function fetchItinerary(id: string) {
  try {
    return await apiCall('GET', `/itineraries/${encodeURIComponent(id)}`, Itinerary);
  } catch (e) {
    if (e instanceof ApiProblem && e.slug === 'itinerary-not-found') return null;
    throw e;
  }
}
