'use client';

import type { DirectConversations } from '@atp/shared';
import Link from 'next/link';
import { useParams } from 'next/navigation';
import { useEffect, useId, useState } from 'react';
import { SearchIcon } from '@/components/icons/SearchIcon';
import { UserPlusIcon } from '@/components/icons/UserPlusIcon';
import { COMPANIONS_PATH, messagePath } from '@/lib/auth/routes';
import { reloadConversations } from '@/lib/messages/actions';
import { watchInbox } from '@/lib/messages/realtime';
import { inboxTime, matchesName, preview } from '@/lib/messages/view';
import { avatarUrl } from '@/lib/posts/image';
import { SUPABASE_URL } from '@/lib/supabase/config';
import styles from './messages.module.css';

type Conversations = DirectConversations['conversations'];

/**
 * Danh sách cuộc trò chuyện. Nằm ở layout nên không được đọc lại khi đổi trang con: tin mình gửi
 * làm mới `initial` (revalidatePath), tin người khác gửi tới qua Realtime thì đọc lại 4.1.
 */
export function Inbox({ meId, initial }: { meId: string; initial: Conversations }) {
  const [conversations, setConversations] = useState(initial);
  const [query, setQuery] = useState('');
  const { userId: openId } = useParams<{ userId?: string }>();
  const searchId = useId();

  useEffect(() => setConversations(initial), [initial]);

  useEffect(() => {
    let stopped = false;
    const reload = () => {
      void reloadConversations().then((list) => {
        if (list && !stopped) setConversations(list.conversations);
      });
    };
    const stop = watchInbox(meId, reload, reload);
    return () => {
      stopped = true;
      stop();
    };
  }, [meId]);

  const now = new Date();
  const shown = conversations.filter(({ user }) => matchesName(user.displayName, query));

  return (
    <>
      <div className={styles.search}>
        <SearchIcon size={20} />
        <label htmlFor={searchId} className={styles.srOnly}>
          Tìm cuộc trò chuyện theo tên
        </label>
        <input
          id={searchId}
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Tìm theo tên"
          autoComplete="off"
        />
      </div>
      {shown.length === 0 ? (
        <p className={styles.listNote} role="status">
          {conversations.length === 0
            ? 'Chưa có cuộc trò chuyện nào. Bấm “Nhắn tin” trên thẻ gợi ý ở Bạn đồng hành để bắt đầu.'
            : 'Không có ai tên như vậy trong tin nhắn của bạn.'}
        </p>
      ) : (
        <ul className={styles.inbox}>
          {shown.map(({ user, lastMessage }) => {
            const src = avatarUrl(SUPABASE_URL, user.avatarPath);
            return (
              <li key={user.userId}>
                <Link
                  href={messagePath(user.userId)}
                  className={styles.inboxItem}
                  aria-current={user.userId === openId ? 'page' : undefined}
                >
                  <span className={styles.avatar} aria-hidden="true">
                    {src ? (
                      // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
                      <img src={src} alt="" loading="lazy" decoding="async" />
                    ) : (
                      user.displayName.trim().charAt(0).toUpperCase() || '?'
                    )}
                  </span>
                  <span className={styles.inboxText}>
                    <span className={styles.inboxTop}>
                      <span className={styles.inboxName}>{user.displayName}</span>
                      <time className={styles.inboxTime} dateTime={lastMessage.createdAt}>
                        {inboxTime(lastMessage.createdAt, now)}
                      </time>
                    </span>
                    <span className={styles.inboxPreview}>{preview(lastMessage)}</span>
                  </span>
                </Link>
              </li>
            );
          })}
        </ul>
      )}
      <Link href={COMPANIONS_PATH} className={styles.findLink}>
        <UserPlusIcon size={20} />
        Tìm bạn đồng hành
      </Link>
    </>
  );
}
