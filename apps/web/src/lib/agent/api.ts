import {
  Conversation,
  ConversationList,
  SuggestAccepted,
  type AgentAnswer,
  type AgentMessage,
  type TripRequest,
} from '@atp/shared';
import { apiCall } from '@/lib/api';
import { supabaseBrowser } from '@/lib/supabase/client';
import type { Chosen } from './history';

// Agent lập lịch (docs/contract/agent.md). Gọi thẳng api từ trình duyệt bằng access token của
// người dùng, như kênh Realtime (4.8) cũng dùng; hai `POST` trả `202` ngay, câu trả lời tới sau.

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
  /**
   * Nhóm của lượt (mục 3 "Lượt có nhóm"): server lấy số người, tổng và các cap từ nhóm, không từ
   * tin nhắn. Bước xếp lịch (4.2) trong cuộc này dùng lại nhóm đó, không cần gửi lại.
   */
  tripId?: string | null;
};

function suggestBody(messages: AgentMessage[], { conversationId, answers, tripId }: SuggestExtra) {
  return {
    messages,
    ...(conversationId ? { conversationId } : {}),
    ...(tripId ? { tripId } : {}),
    ...(answers && answers.length > 0
      ? { answers: answers.map(({ question, answer }) => ({ question, answer })) }
      : {}),
  };
}

/**
 * 4.1: gửi cả hội thoại. Api lưu tin người dùng rồi trả `202` ngay; câu trả lời của Agent tới sau
 * qua Supabase Realtime (4.8, `./realtime`).
 */
export async function suggest(
  messages: AgentMessage[],
  signal?: AbortSignal,
  extra: SuggestExtra = {},
) {
  return apiCall('POST', '/agent/suggest', SuggestAccepted, {
    token: await accessToken(),
    body: suggestBody(messages, extra),
    signal,
  });
}

/**
 * 4.2: xếp lịch trên các điểm người dùng giữ lại (xác nhận 1) trong cuộc `conversationId`. Api lưu
 * lựa chọn thành tin `selection` rồi trả `202`; lịch (tin `schedule`) hoặc tin `error` tới sau qua
 * Supabase Realtime (4.8), như 4.1.
 */
export async function schedule(
  request: TripRequest,
  { placeIds, pinnedIds, droppedIds }: Chosen,
  conversationId: string,
  signal?: AbortSignal,
) {
  return apiCall('POST', '/agent/schedule', SuggestAccepted, {
    token: await accessToken(),
    body: { request, placeIds, pinnedIds, droppedIds, conversationId },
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
