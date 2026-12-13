import {
  Itinerary,
  ItineraryCheck,
  type ItineraryInput,
  type ItineraryStopInput,
  type TripRequest,
} from '@atp/shared';
import { apiCall } from '@/lib/api';
import { supabaseBrowser } from '@/lib/supabase/client';

// Lịch trình đã lưu (docs/contract/itineraries.md), gọi từ trình duyệt bằng access token của
// người dùng. Dùng được ở mọi nơi cần kiểm tra hay lưu một lịch: màn xếp thủ công, bước xem lại
// lịch của Agent, trang một lịch đã lưu. Đọc ở server thì dùng `./saved`.

/** Access token của phiên hiện tại, lấy lúc gọi để luôn là token mới nhất. */
async function accessToken(): Promise<string | null> {
  const { data } = await supabaseBrowser().auth.getSession();
  return data.session?.access_token ?? null;
}

export const itineraryHref = (id: string) => `/itinerary/${id}`;

/** 4.1: tên, giá, thời gian đi lại, chi phí và vi phạm của một bản nháp. Không lưu gì. Ngày
 * thứ `d` của `days` là `request.day` cộng `d` ngày. */
export async function checkItinerary(
  request: TripRequest,
  days: ItineraryStopInput[][],
  signal?: AbortSignal,
) {
  return apiCall('POST', '/itineraries/check', ItineraryCheck, {
    token: await accessToken(),
    body: { request, days: days.map((stops) => ({ stops })) },
    signal,
  });
}

/** 4.2: lưu một lịch mới. Lịch còn vi phạm thì api trả `422 plan-rejected`. */
export async function createItinerary(input: ItineraryInput, idempotencyKey: string) {
  return apiCall('POST', '/itineraries', Itinerary, {
    token: await accessToken(),
    body: input,
    idempotencyKey,
  });
}

/** 4.5: thay toàn bộ một lịch đã lưu. */
export async function replaceItinerary(id: string, input: ItineraryInput) {
  return apiCall('PUT', `/itineraries/${encodeURIComponent(id)}`, Itinerary, {
    token: await accessToken(),
    body: input,
  });
}

/** 4.6: xoá một lịch. */
export async function deleteItinerary(id: string) {
  return apiCall('DELETE', `/itineraries/${encodeURIComponent(id)}`, null, {
    token: await accessToken(),
  });
}
