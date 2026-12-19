import { type DirectMessage, isKnownMessage } from '@atp/shared';
import type { Metadata } from 'next';
import Link from 'next/link';
import { ChatIcon } from '@/components/icons/ChatIcon';
import { COMPANIONS_PATH, messagePath } from '@/lib/auth/routes';
import { lora } from '@/lib/fonts';
import { ApiProblem, fetchConversations } from '@/lib/messages/api';
import { avatarUrl } from '@/lib/posts/image';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import styles from '../app.module.css';
import messageStyles from './messages.module.css';

export const metadata: Metadata = { title: 'Tin nhắn · AI Travel Planner' };

const timeFormat = new Intl.DateTimeFormat('vi-VN', {
  timeZone: 'Asia/Ho_Chi_Minh',
  hour: '2-digit',
  minute: '2-digit',
  day: '2-digit',
  month: '2-digit',
});

/** Một dòng xem trước của tin cuối. */
function preview(m: DirectMessage): string {
  if (!isKnownMessage(m)) return 'Tin nhắn';
  const prefix = m.isMine ? 'Bạn: ' : '';
  if (m.kind === 'trip_invite') return `${prefix}Lời mời vào nhóm ${m.tripInvite?.tripName ?? ''}`;
  return `${prefix}${m.body ?? ''}`;
}

function Heading() {
  return (
    <header className={messageStyles.head}>
      <h1 className={`${messageStyles.title} ${lora.className}`}>Tin nhắn</h1>
      <p className={messageStyles.lede}>
        Trò chuyện với bạn đồng hành và rủ nhau vào nhóm đi chơi.
      </p>
    </header>
  );
}

export default async function MessagesPage() {
  if (!isSupabaseConfigured) {
    return (
      <main className={styles.main}>
        <Heading />
        <p className={styles.empty}>Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).</p>
      </main>
    );
  }

  let list;
  try {
    list = await fetchConversations();
  } catch (e) {
    const signedOut = e instanceof ApiProblem && e.slug === 'unauthenticated';
    return (
      <main className={styles.main}>
        <Heading />
        <p className={styles.empty} role="alert">
          {signedOut
            ? 'Phiên đăng nhập đã hết. Đăng nhập lại để xem tin nhắn.'
            : 'Chưa tải được tin nhắn. Thử tải lại trang sau ít phút.'}
        </p>
      </main>
    );
  }

  return (
    <main className={styles.main}>
      <Heading />
      {list.conversations.length === 0 ? (
        <div className={messageStyles.empty}>
          <span className={messageStyles.emptyIcon} aria-hidden="true">
            <ChatIcon size={32} />
          </span>
          <h2 className={`${messageStyles.emptyTitle} ${lora.className}`}>
            Chưa có cuộc trò chuyện nào
          </h2>
          <p className={messageStyles.emptyText}>
            Bấm &ldquo;Nhắn tin&rdquo; trên thẻ gợi ý ở Bạn đồng hành để bắt đầu.
          </p>
          <Link href={COMPANIONS_PATH} className={messageStyles.pillButton}>
            Tìm bạn đồng hành
          </Link>
        </div>
      ) : (
        <ul className={messageStyles.inbox} aria-label="Các cuộc trò chuyện">
          {list.conversations.map(({ user, lastMessage }) => {
            const src = avatarUrl(SUPABASE_URL, user.avatarPath);
            return (
              <li key={user.userId}>
                <Link href={messagePath(user.userId)} className={messageStyles.inboxItem}>
                  <span className={messageStyles.avatar} aria-hidden="true">
                    {src ? (
                      // Ảnh từ bucket public của Supabase; next/image cần cấu hình domain nên dùng <img>.
                      <img src={src} alt="" loading="lazy" decoding="async" />
                    ) : (
                      user.displayName.trim().charAt(0).toUpperCase() || '?'
                    )}
                  </span>
                  <span className={messageStyles.inboxText}>
                    <span className={messageStyles.inboxName}>{user.displayName}</span>
                    <span className={messageStyles.inboxPreview}>{preview(lastMessage)}</span>
                  </span>
                  <time className={messageStyles.inboxTime} dateTime={lastMessage.createdAt}>
                    {timeFormat.format(new Date(lastMessage.createdAt))}
                  </time>
                </Link>
              </li>
            );
          })}
        </ul>
      )}
    </main>
  );
}
