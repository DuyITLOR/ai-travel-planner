import type { DirectConversations } from '@atp/shared';
import type { ReactNode } from 'react';
import { DataCredits } from '@/components/DataCredits';
import { lora } from '@/lib/fonts';
import { ApiProblem, fetchConversations } from '@/lib/messages/api';
import { isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import styles from '../app.module.css';
import { Inbox } from './Inbox';
import messageStyles from './messages.module.css';

async function load(): Promise<{ list: DirectConversations } | { error: string }> {
  if (!isSupabaseConfigured) {
    return { error: 'Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*).' };
  }
  try {
    return { list: await fetchConversations() };
  } catch (e) {
    const signedOut = e instanceof ApiProblem && e.slug === 'unauthenticated';
    return {
      error: signedOut
        ? 'Phiên đăng nhập đã hết. Đăng nhập lại để xem tin nhắn.'
        : 'Chưa tải được tin nhắn. Thử tải lại trang sau ít phút.',
    };
  }
}

/**
 * Hai cột: danh sách cuộc trò chuyện (giữ nguyên khi đổi người) và khung chat là trang con. Màn hẹp
 * chỉ hiện một cột: trang con có `data-thread` thì hiện khung chat, không thì hiện danh sách.
 */
export default async function MessagesLayout({ children }: { children: ReactNode }) {
  const [loaded, me] = await Promise.all([load(), isSupabaseConfigured ? currentUser() : null]);
  return (
    <main className={styles.fill} data-messages>
      <div className={messageStyles.split}>
        <section className={messageStyles.list} aria-label="Các cuộc trò chuyện">
          <h1 className={`${messageStyles.title} ${lora.className}`}>Tin nhắn</h1>
          {'list' in loaded && me ? (
            <Inbox meId={me.id} initial={loaded.list.conversations} />
          ) : (
            <p className={messageStyles.listNote} role="alert">
              {'error' in loaded
                ? loaded.error
                : 'Phiên đăng nhập đã hết. Đăng nhập lại để xem tin nhắn.'}
            </p>
          )}
          <DataCredits compact />
        </section>
        {children}
      </div>
    </main>
  );
}
