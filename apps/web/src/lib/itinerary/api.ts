import {
  Itinerary,
  ItineraryCheck,
  type ItineraryInput,
  type ItineraryStopInput,
  PlanSessionOpened,
  type PlanSessionRef,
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
 * thứ `d` của `days` là `request.day` cộng `d` ngày. `session`: phiên lập lịch đếm lần kiểm tra
 * có vi phạm (3.2 "Phiên lập lịch"). */
export async function checkItinerary(
  request: TripRequest,
  days: ItineraryStopInput[][],
  signal?: AbortSignal,
  session?: PlanSessionRef,
) {
  return apiCall('POST', '/itineraries/check', ItineraryCheck, {
    token: await accessToken(),
    body: {
      request,
      days: days.map((stops) => ({ stops })),
      ...(session ? { session: { id: session.id } } : {}),
    },
    signal,
  });
}

/** 4.2: lưu một lịch mới. Lịch còn vi phạm thì api trả `422 plan-rejected`. `session` không thuộc
 * dấu vân tay của key (4.2), nên key chỉ tính trên `input`. */
export async function createItinerary(
  input: ItineraryInput,
  idempotencyKey: string,
  session?: PlanSessionRef,
) {
  return apiCall('POST', '/itineraries', Itinerary, {
    token: await accessToken(),
    body: session ? { ...input, session } : input,
    idempotencyKey,
  });
}

/** 4.5: thay toàn bộ một lịch đã lưu. `version` là phiên bản người dùng đã đọc: có người lưu bản
 * khác sau đó thì api trả `409 itinerary-conflict` kèm bản đang lưu (`conflictOf`). */
export async function replaceItinerary(
  id: string,
  input: ItineraryInput,
  version?: number,
  session?: PlanSessionRef,
) {
  return apiCall('PUT', `/itineraries/${encodeURIComponent(id)}`, Itinerary, {
    token: await accessToken(),
    body: {
      ...input,
      ...(version !== undefined ? { version } : {}),
      ...(session ? { session } : {}),
    },
  });
}

/** 4.8: mở một phiên lập lịch khi người dùng mở màn tạo lịch mới. */
export async function openPlanSession(mode: 'agent' | 'manual' | null, signal?: AbortSignal) {
  return apiCall('POST', '/plan-sessions', PlanSessionOpened, {
    token: await accessToken(),
    body: { mode },
    signal,
  });
}

/** 4.6: xoá một lịch. */
export async function deleteItinerary(id: string) {
  return apiCall('DELETE', `/itineraries/${encodeURIComponent(id)}`, null, {
    token: await accessToken(),
  });
}
