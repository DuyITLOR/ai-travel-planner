'use client';

import {
  DIRECT_MESSAGE_MAX,
  type DirectMessage,
  type DirectTripInvite,
  inviteLink,
  isKnownMessage,
} from '@atp/shared';
import Link from 'next/link';
import {
  type KeyboardEvent,
  useActionState,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from 'react';
import { ArrowLeftIcon } from '@/components/icons/ArrowLeftIcon';
import { ArrowUpIcon } from '@/components/icons/ArrowUpIcon';
import { UsersIcon } from '@/components/icons/UsersIcon';
import { MESSAGES_PATH } from '@/lib/auth/routes';
import { type SendState, reloadThread, sendMessage } from '@/lib/messages/actions';
import { mergeMessages, watchThread } from '@/lib/messages/realtime';
import { messageRows } from '@/lib/messages/view';
import styles from '../messages.module.css';
import { InviteDialog, type TripOption } from './InviteDialog';

export type Peer = { userId: string; name: string; initial: string; avatarSrc: string | null };

const fullFormat = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  dateStyle: 'medium',
  timeStyle: 'short',
});

/** Thẻ lời mời vào nhóm (messages.md 3.2): người nhận vào bằng trang `/trips/join/<token>` có sẵn. */
function InviteCard({ invite, isMine }: { invite: DirectTripInvite; isMine: boolean }) {
  return (
    <div className={styles.inviteCard}>
      <span className={styles.inviteIcon} aria-hidden="true">
        <UsersIcon size={22} />
      </span>
      <span className={styles.inviteText}>
        <span className={styles.inviteLabel}>
          {isMine ? 'Bạn đã mời vào nhóm' : 'Lời mời vào nhóm'}
        </span>
        <strong className={styles.inviteName}>{invite.tripName}</strong>
      </span>
      {invite.tripId === null ? (
        <span className={styles.inviteGone}>Nhóm này đã bị xoá.</span>
      ) : (
        !isMine && (
          <Link href={inviteLink('', invite.token)} className={styles.pillButton}>
            Vào nhóm
          </Link>
        )
      )}
    </div>
  );
}

/**
 * Một cuộc trò chuyện 1-1 (docs/contract/messages.md 4.2–4.4): tin cũ → mới, tin mới của người kia
 * tới qua Realtime, ô soạn tin và nút "Mời vào nhóm".
 */
export function Thread({
  meId,
  peer,
  initialMessages,
  initialHasMore,
  trips,
}: {
  meId: string;
  peer: Peer;
  initialMessages: DirectMessage[];
  initialHasMore: boolean;
  trips: TripOption[] | null;
}) {
  const [messages, setMessages] = useState(initialMessages);
  const [hasMore, setHasMore] = useState(initialHasMore);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [olderError, setOlderError] = useState('');
  const [draft, setDraft] = useState('');
  const listRef = useRef<HTMLOListElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const composerId = useId();
  const errorId = useId();
  const [state, action, pending] = useActionState<SendState, FormData>(sendMessage, {});
  const [notice, setNotice] = useState('');

  const add = useCallback((incoming: DirectMessage[]) => {
    setMessages((current) => mergeMessages(current, incoming));
  }, []);

  useEffect(() => {
    if (state.message) {
      add([state.message]);
      setDraft('');
    }
  }, [state.message, state.at, add]);

  // Tin mới của người kia; đọc lại 4.2 mỗi lần kênh sẵn sàng để bắt tin đã lỡ khi mất kết nối.
  useEffect(
    () =>
      watchThread(
        peer.userId,
        meId,
        (m) => add([m]),
        () => {
          void reloadThread(peer.userId).then((t) => {
            if (t) add(t.messages);
          });
        },
      ),
    [peer.userId, meId, add],
  );

  // Cuộn xuống cuối khi có tin mới nhất khác (không cuộn khi tải tin cũ hơn). Không có hiệu ứng
  // cuộn, nên không cần xét prefers-reduced-motion.
  const lastId = messages.at(-1)?.id;
  useEffect(() => {
    const list = listRef.current;
    if (list) list.scrollTop = list.scrollHeight;
  }, [lastId]);

  async function loadOlder() {
    const oldest = messages[0]?.id;
    if (oldest === undefined) return;
    setLoadingOlder(true);
    setOlderError('');
    const page = await reloadThread(peer.userId, oldest);
    setLoadingOlder(false);
    if (!page) {
      setOlderError('Chưa tải được tin cũ hơn. Thử lại sau.');
      return;
    }
    add(page.messages);
    setHasMore(page.hasMore);
  }

  const onInviteSent = useCallback(
    (m: DirectMessage) => {
      add([m]);
      setNotice(`Đã gửi lời mời vào ${m.tripInvite?.tripName ?? 'nhóm'}.`);
    },
    [add],
  );

  function onKeyDown(e: KeyboardEvent<HTMLTextAreaElement>) {
    // Enter gửi, Shift+Enter xuống dòng; không gửi khi bộ gõ tiếng Việt đang ghép chữ.
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      if (!pending && draft.trim()) formRef.current?.requestSubmit();
    }
  }

  const rows = messageRows(messages.filter(isKnownMessage), new Date());
  const length = [...draft.trim()].length;

  return (
    <section className={styles.thread} aria-label={`Trò chuyện với ${peer.name}`} data-thread>
      <header className={styles.threadHead}>
        <Link href={MESSAGES_PATH} className={styles.back} aria-label="Tất cả tin nhắn">
          <ArrowLeftIcon size={22} />
        </Link>
        <span className={styles.avatar} aria-hidden="true">
          {peer.avatarSrc ? (
            // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
            <img src={peer.avatarSrc} alt="" loading="lazy" decoding="async" />
          ) : (
            peer.initial
          )}
        </span>
        <h2 className={styles.threadName}>{peer.name}</h2>
        <InviteDialog
          userId={peer.userId}
          peerName={peer.name}
          trips={trips}
          onSent={onInviteSent}
        />
      </header>

      <ol ref={listRef} className={styles.messages} aria-label="Tin nhắn" aria-live="polite">
        {hasMore && (
          <li className={styles.older}>
            <button
              type="button"
              className={styles.textButton}
              onClick={() => void loadOlder()}
              disabled={loadingOlder}
            >
              {loadingOlder ? 'Đang tải…' : 'Xem tin cũ hơn'}
            </button>
            {olderError && (
              <span role="alert" className={styles.olderError}>
                {olderError}
              </span>
            )}
          </li>
        )}
        {rows.length === 0 && (
          <li className={styles.threadEmpty}>
            Chưa có tin nào. Gửi lời chào tới {peer.name}, hoặc mời vào một nhóm đi chơi.
          </li>
        )}
        {rows.map(({ message: m, day, time, first, last }) => (
          <li key={m.id} className={styles.row} data-mine={m.isMine} data-first={first}>
            {day && <p className={styles.day}>{day}</p>}
            <div className={styles.line}>
              {!m.isMine && (
                <span className={styles.smallAvatar} data-hidden={!last} aria-hidden="true">
                  {peer.avatarSrc ? (
                    <img src={peer.avatarSrc} alt="" loading="lazy" decoding="async" />
                  ) : (
                    peer.initial
                  )}
                </span>
              )}
              {m.kind === 'trip_invite' && m.tripInvite ? (
                <InviteCard invite={m.tripInvite} isMine={m.isMine} />
              ) : (
                <p className={styles.bubble} data-first={first} data-last={last}>
                  {m.body}
                </p>
              )}
            </div>
            {last && (
              <time
                className={styles.time}
                dateTime={m.createdAt}
                title={fullFormat.format(new Date(m.createdAt))}
              >
                {time}
              </time>
            )}
          </li>
        ))}
      </ol>

      <p role="status" className={styles.notice}>
        {notice}
      </p>

      <form ref={formRef} action={action} className={styles.composer}>
        <input type="hidden" name="userId" value={peer.userId} />
        <label htmlFor={composerId} className={styles.srOnly}>
          Tin nhắn tới {peer.name}
        </label>
        <textarea
          id={composerId}
          name="body"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={onKeyDown}
          rows={1}
          placeholder="Nhập tin nhắn…"
          className={styles.composerInput}
          aria-invalid={state.error ? true : undefined}
          aria-describedby={state.error ? errorId : undefined}
        />
        <button
          type="submit"
          className={styles.sendButton}
          aria-label={pending ? 'Đang gửi' : 'Gửi'}
          disabled={pending || length === 0 || length > DIRECT_MESSAGE_MAX}
        >
          <ArrowUpIcon size={22} />
        </button>
        {length > DIRECT_MESSAGE_MAX - 100 && (
          <span className={styles.counter} data-over={length > DIRECT_MESSAGE_MAX}>
            {length}/{DIRECT_MESSAGE_MAX}
          </span>
        )}
        {state.error && (
          <p id={errorId} role="alert" className={styles.composerError}>
            {state.error}
          </p>
        )}
      </form>
    </section>
  );
}
