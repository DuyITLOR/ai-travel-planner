import { ScheduleReply, SuggestReply, type AgentMessage, type TripRequest } from '@atp/shared';
import { apiCall } from '@/lib/api';
import { supabaseBrowser } from '@/lib/supabase/client';

// Agent lập lịch (docs/contract/agent.md). Gọi thẳng api từ trình duyệt, không qua server action:
// một request có thể chạy tới 90 giây, quá giới hạn thời gian của function trên Vercel.

/** Access token của phiên hiện tại, lấy lúc gọi để luôn là token mới nhất. */
async function accessToken(): Promise<string | null> {
  const { data } = await supabaseBrowser().auth.getSession();
  return data.session?.access_token ?? null;
}

/** 4.1: gửi cả hội thoại, nhận một câu hỏi hoặc danh sách điểm đề xuất. */
export async function suggest(messages: AgentMessage[], signal?: AbortSignal) {
  return apiCall('POST', '/agent/suggest', SuggestReply, {
    token: await accessToken(),
    body: { messages },
    signal,
  });
}

/** 4.2: xếp lịch trên các điểm người dùng giữ lại (xác nhận 1). */
export async function schedule(request: TripRequest, placeIds: string[], signal?: AbortSignal) {
  return apiCall('POST', '/agent/schedule', ScheduleReply, {
    token: await accessToken(),
    body: { request, placeIds },
    signal,
  });
}
