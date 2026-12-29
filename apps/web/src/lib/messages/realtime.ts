import { type DirectMessage, rowToDirectMessage } from '@atp/shared';
import type { RealtimeChannel } from '@supabase/supabase-js';
import { supabaseBrowser } from '@/lib/supabase/client';

// Nhận tin mới của một cuộc trò chuyện qua Supabase Realtime (docs/contract/messages.md, đầu file).

/**
 * Nghe tin `otherId` gửi tới người đang đăng nhập. RLS của `direct_messages` chỉ gửi tin của cặp
 * mình ở trong và không chặn nhau, nên lọc `sender_id` là đủ: tin mình gửi đã có từ response.
 * `onSubscribed` chạy mỗi lần kênh sẵn sàng, kể cả sau khi kết nối lại, để người gọi đọc lại 4.2
 * bắt các tin đã lỡ. Trả hàm huỷ.
 */
export function watchThread(
  otherId: string,
  meId: string,
  onMessage: (message: DirectMessage) => void,
  onSubscribed?: () => void,
): () => void {
  return watchInserts(
    `direct-messages:${otherId}`,
    `sender_id=eq.${otherId}`,
    meId,
    onMessage,
    onSubscribed,
  );
}

/** Nghe tin của bất kỳ ai gửi tới người đang đăng nhập, để danh sách cuộc trò chuyện đọc lại 4.1. */
export function watchInbox(
  meId: string,
  onMessage: (message: DirectMessage) => void,
  onSubscribed?: () => void,
): () => void {
  return watchInserts(
    `direct-messages-inbox:${meId}`,
    `recipient_id=eq.${meId}`,
    meId,
    onMessage,
    onSubscribed,
  );
}

function watchInserts(
  name: string,
  filter: string,
  meId: string,
  onMessage: (message: DirectMessage) => void,
  onSubscribed?: () => void,
): () => void {
  const client = supabaseBrowser();
  let channel: RealtimeChannel | null = null;
  let stopped = false;

  void (async () => {
    // Không có token thì kênh vẫn SUBSCRIBED nhưng im: RLS không cho đọc dòng nào.
    try {
      const { data } = await client.auth.getSession();
      if (stopped) return;
      await client.realtime.setAuth(data.session?.access_token ?? null);
    } catch {
      // Không lấy được phiên: vẫn subscribe; đọc lại sau SUBSCRIBED lo phần còn lại.
    }
    if (stopped) return;
    channel = client
      .channel(name)
      .on(
        'postgres_changes',
        {
          event: 'INSERT',
          schema: 'public',
          table: 'direct_messages',
          filter,
        },
        (change) => {
          const message = rowToDirectMessage(change.new, meId);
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

/** Gộp hai danh sách tin theo `id`, cũ → mới; tin trùng id lấy bản ở `incoming`. */
export function mergeMessages(
  current: DirectMessage[],
  incoming: DirectMessage[],
): DirectMessage[] {
  const byId = new Map<number, DirectMessage>();
  for (const m of current) byId.set(m.id, m);
  for (const m of incoming) byId.set(m.id, m);
  return [...byId.values()].sort((a, b) => a.id - b.id);
}
