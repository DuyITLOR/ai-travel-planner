import { rowToStoredMessage, type StoredMessage } from '@atp/shared';
import type { RealtimeChannel } from '@supabase/supabase-js';
import { supabaseBrowser } from '@/lib/supabase/client';

// Nhận câu trả lời của Agent qua Supabase Realtime (docs/contract/agent.md mục 4.1, 4.8).

/** 4.1: quá chừng này không thấy tin Agent thì coi lượt là hỏng (server tự dừng ở 330 s). */
export const REPLY_TIMEOUT_MS = 340_000;

/**
 * 4.8: trong lúc chờ, đọc lại 4.7 sau mỗi khoảng này. `SUBSCRIBED` không bảo đảm Supabase đã theo
 * dõi bảng, nên tin Agent tới nhanh ở lượt đầu của một cuộc vừa tạo có thể lỡ event.
 */
export const POLL_INTERVAL_MS = 4_000;

/**
 * Đọc `read()` mỗi `intervalMs` cho tới khi thấy tin Agent có `id > afterId`, rồi gọi `onReply` đúng
 * một lần. Lần đọc lỗi bị bỏ qua, lần sau đọc lại. Không chồng request: lần sau chỉ hẹn khi lần trước
 * xong. Trả hàm dừng.
 */
export function pollReply(
  read: () => Promise<StoredMessage[]>,
  afterId: number,
  onReply: (message: StoredMessage) => void,
  intervalMs: number = POLL_INTERVAL_MS,
): () => void {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const tick = async () => {
    try {
      const reply = replyFor(await read(), afterId);
      if (stopped) return;
      if (reply) {
        stopped = true;
        onReply(reply);
        return;
      }
    } catch {
      // Mạng chập chờn: lần sau đọc lại; Realtime hay hẹn giờ 340 s vẫn còn.
    }
    if (!stopped) timer = setTimeout(() => void tick(), intervalMs);
  };
  timer = setTimeout(() => void tick(), intervalMs);
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}

/**
 * Nghe các tin mới của một cuộc. `onMessage` nhận từng dòng đã đọc được (dòng sai hình bị bỏ);
 * `onSubscribed` chạy mỗi lần kênh sẵn sàng, kể cả sau khi kết nối lại, để người gọi đọc lại 4.7
 * bắt các tin đã lỡ. Trả hàm huỷ.
 */
export function watchConversation(
  conversationId: string,
  onMessage: (message: StoredMessage) => void,
  onSubscribed?: () => void,
): () => void {
  const client = supabaseBrowser();
  let channel: RealtimeChannel | null = null;
  let stopped = false;

  void (async () => {
    // RLS chỉ gửi tin của cuộc người dùng sở hữu; không có token thì kênh vẫn SUBSCRIBED nhưng im.
    try {
      const { data } = await client.auth.getSession();
      if (stopped) return;
      await client.realtime.setAuth(data.session?.access_token ?? null);
    } catch {
      // Không lấy được phiên: vẫn subscribe; GET 4.7 sau SUBSCRIBED và hẹn giờ 340 s lo phần còn lại.
    }
    if (stopped) return;
    channel = client
      .channel(`agent-messages:${conversationId}`)
      .on(
        'postgres_changes',
        {
          event: 'INSERT',
          schema: 'public',
          table: 'agent_messages',
          filter: `conversation_id=eq.${conversationId}`,
        },
        (change) => {
          const message = rowToStoredMessage(change.new);
          if (message) onMessage(message);
        },
      )
      .subscribe((status) => {
        if (status === 'SUBSCRIBED') onSubscribed?.();
      });
  })();

  return () => {
    stopped = true;
    if (channel) void client.removeChannel(channel);
  };
}

/**
 * 4.1: tin Agent kết thúc lượt là tin Agent có `id` nhỏ nhất lớn hơn `afterId` (id của tin người
 * dùng vừa gửi). Tin không có `id` (api cũ) không bao giờ được chọn.
 */
export function replyFor(messages: StoredMessage[], afterId: number): StoredMessage | null {
  let best: StoredMessage | null = null;
  for (const m of messages) {
    if (m.role !== 'assistant' || m.id === undefined || m.id <= afterId) continue;
    if (best === null || (best.id !== undefined && m.id < best.id)) best = m;
  }
  return best;
}
