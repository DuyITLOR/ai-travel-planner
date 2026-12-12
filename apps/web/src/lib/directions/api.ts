import { Directions } from '@atp/shared';
import { apiCall } from '@/lib/api';
import { supabaseBrowser } from '@/lib/supabase/client';

// Đường đi theo đường bộ giữa các điểm (docs/contract/directions.md), gọi từ trình duyệt bằng
// access token của người dùng. api hỏi OSRM; web không gọi thẳng.

/** Access token của phiên hiện tại, lấy lúc gọi để luôn là token mới nhất. */
async function accessToken(): Promise<string | null> {
  const { data } = await supabaseBrowser().auth.getSession();
  return data.session?.access_token ?? null;
}

/** 4.1: đường đi qua `placeIds` theo thứ tự. Lỗi là `ApiProblem`; response sai dạng thì Zod ném. */
export async function fetchDirections(placeIds: string[], signal?: AbortSignal) {
  const places = placeIds.map(encodeURIComponent).join(',');
  return apiCall('GET', `/directions?places=${places}`, Directions, {
    token: await accessToken(),
    signal,
  });
}
