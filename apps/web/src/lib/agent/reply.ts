import type { StoredMessage } from '@atp/shared';
import { conversation } from './api';
import { REPLY_TIMEOUT_MS, pollReply, replyFor, watchConversation } from './realtime';

/** 4.1: quá `REPLY_TIMEOUT_MS` mà chưa thấy tin Agent của lượt. */
export class ReplyTimeout extends Error {}

/**
 * Chờ tin Agent kết thúc lượt (docs/contract/agent.md 4.1, 4.8): tin `assistant` đầu tiên có
 * `id > afterId` trong cuộc, tới qua Realtime hoặc qua lần đọc lại 4.7. Từ chối bằng `ReplyTimeout`
 * sau 340 giây, bằng `AbortError` khi `signal` huỷ.
 */
export function awaitReply(
  conversationId: string,
  afterId: number,
  signal: AbortSignal,
): Promise<StoredMessage> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) {
      reject(new DOMException('Aborted', 'AbortError'));
      return;
    }
    let done = false;
    let stopWatch = () => {};
    let stopPoll = () => {};
    const settle = (end: () => void) => {
      if (done) return;
      done = true;
      stopWatch();
      stopPoll();
      clearTimeout(timer);
      signal.removeEventListener('abort', onAbort);
      end();
    };
    const onAbort = () => settle(() => reject(new DOMException('Aborted', 'AbortError')));
    const read = async () => (await conversation(conversationId, signal)).messages;
    const timer = setTimeout(() => settle(() => reject(new ReplyTimeout())), REPLY_TIMEOUT_MS);
    signal.addEventListener('abort', onAbort);
    stopWatch = watchConversation(
      conversationId,
      (m) => {
        if (replyFor([m], afterId)) settle(() => resolve(m));
      },
      // Kênh vừa sẵn sàng (hoặc nối lại): đọc 4.7 để bắt tin đã lỡ.
      () => {
        read()
          .then((messages) => {
            const reply = replyFor(messages, afterId);
            if (reply) settle(() => resolve(reply));
          })
          .catch(() => {});
      },
    );
    stopPoll = pollReply(read, afterId, (m) => settle(() => resolve(m)));
    if (done) {
      stopWatch();
      stopPoll();
    }
  });
}
