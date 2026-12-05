import {
  Conversation,
  ConversationList,
  ScheduleReply,
  SuggestReply,
  type AgentAnswer,
  type AgentMessage,
  type TripRequest,
} from '@atp/shared';
import { apiCall } from '@/lib/api';
import { supabaseBrowser } from '@/lib/supabase/client';

// Agent lập lịch (docs/contract/agent.md). Gọi thẳng api từ trình duyệt, không qua server action:
// một request có thể chạy tới 90 giây, quá giới hạn thời gian của function trên Vercel.

/** Access token của phiên hiện tại, lấy lúc gọi để luôn là token mới nhất. */
async function accessToken(): Promise<string | null> {
  const { data } = await supabaseBrowser().auth.getSession();
  return data.session?.access_token ?? null;
}

/** Trường tuỳ chọn của 4.1: chỉ gửi khi có, để body của lượt không lưu giữ nguyên như cũ. */
export type SuggestExtra = {
  /** Cuộc chứa lượt này; không có thì server tạo cuộc mới. */
  conversationId?: string | null;
  /** Tin cuối là câu trả lời form câu hỏi: các cặp hỏi/đáp để lưu và hiện lại. */
  answers?: AgentAnswer[];
};

/** 4.1: gửi cả hội thoại, nhận một câu hỏi hoặc danh sách điểm đề xuất. */
export async function suggest(
  messages: AgentMessage[],
  signal?: AbortSignal,
  { conversationId, answers }: SuggestExtra = {},
) {
  return apiCall('POST', '/agent/suggest', SuggestReply, {
    token: await accessToken(),
    body: {
      messages,
      ...(conversationId ? { conversationId } : {}),
      ...(answers && answers.length > 0
        ? { answers: answers.map(({ question, answer }) => ({ question, answer })) }
        : {}),
    },
    signal,
  });
}

/** 4.2: xếp lịch trên các điểm người dùng giữ lại (xác nhận 1); có cuộc thì lịch được lưu vào đó. */
export async function schedule(
  request: TripRequest,
  placeIds: string[],
  signal?: AbortSignal,
  conversationId?: string | null,
) {
  return apiCall('POST', '/agent/schedule', ScheduleReply, {
    token: await accessToken(),
    body: { request, placeIds, ...(conversationId ? { conversationId } : {}) },
    signal,
  });
}

/** 4.6: các cuộc chat của người dùng, mới nhất trước. */
export async function conversations(signal?: AbortSignal) {
  return apiCall('GET', '/agent/conversations', ConversationList, {
    token: await accessToken(),
    signal,
  });
}

/** 4.7: một cuộc chat với các tin theo thứ tự đã gửi. */
export async function conversation(id: string, signal?: AbortSignal) {
  return apiCall('GET', `/agent/conversations/${encodeURIComponent(id)}`, Conversation, {
    token: await accessToken(),
    signal,
  });
}
