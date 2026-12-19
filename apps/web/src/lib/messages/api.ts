import { DirectConversations, DirectMessage, DirectThread } from '@atp/shared';
import { ApiProblem, apiCall as call } from '@/lib/api-server';

// Nhắn tin 1-1 qua api Rust (docs/contract/messages.md). Chỉ chạy trên server: `apiCall` gửi kèm
// access token của phiên Supabase, api tự kiểm tra token.

export { ApiProblem };

const threadPath = (userId: string) => `/messages/${encodeURIComponent(userId)}`;

/** Mục 4.1. */
export function fetchConversations() {
  return call('GET', '/messages', DirectConversations);
}

/** Mục 4.2: tin cũ → mới; `before` là id của tin cũ nhất đang có, để đọc trang trước. */
export function fetchThread(userId: string, before?: number) {
  const query = before === undefined ? '' : `?before=${before}`;
  return call('GET', `${threadPath(userId)}${query}`, DirectThread);
}

/** Mục 4.3. */
export function sendMessageApi(userId: string, body: string) {
  return call('POST', threadPath(userId), DirectMessage, { body });
}

/** Mục 4.4: tên nhóm và token do api đọc từ trip, client chỉ gửi id. */
export function sendTripInviteApi(userId: string, tripId: string) {
  return call('POST', `${threadPath(userId)}/trip-invite`, DirectMessage, { tripId });
}
