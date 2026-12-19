import { DirectUserId, TRIP_MAX_MEMBERS, type Trip } from '@atp/shared';
import type { Metadata } from 'next';
import Link from 'next/link';
import { ArrowLeftIcon } from '@/components/icons/ArrowLeftIcon';
import { MESSAGES_PATH } from '@/lib/auth/routes';
import { ApiProblem, fetchThread } from '@/lib/messages/api';
import { avatarUrl } from '@/lib/posts/image';
import { SUPABASE_URL, isSupabaseConfigured } from '@/lib/supabase/config';
import { currentUser } from '@/lib/supabase/server';
import { listTrips } from '@/lib/trips/api';
import styles from '../../app.module.css';
import messageStyles from '../messages.module.css';
import type { TripOption } from './InviteDialog';
import { Thread } from './Thread';

export const metadata: Metadata = { title: 'Tin nhắn · AI Travel Planner' };

/** Nhóm người gọi có thể mời `otherId` vào, kèm lý do khi chưa mời được (messages.md 4.4). */
function tripOption(trip: Trip, otherId: string): TripOption {
  let blocked: string | null = null;
  if (trip.members.some((m) => m.userId === otherId)) blocked = 'Đã ở trong nhóm';
  else if (trip.members.length >= TRIP_MAX_MEMBERS) blocked = `Đã đủ ${TRIP_MAX_MEMBERS} người`;
  else if (!trip.invite) blocked = 'Link mời đã hết hạn';
  return { id: trip.id, name: trip.name, memberCount: trip.members.length, blocked };
}

function BackLink() {
  return (
    <Link href={MESSAGES_PATH} className={messageStyles.back}>
      <ArrowLeftIcon size={20} />
      Tất cả tin nhắn
    </Link>
  );
}

function Unavailable({ text }: { text: string }) {
  return (
    <main className={styles.main}>
      <BackLink />
      <p className={styles.empty} role="alert">
        {text}
      </p>
    </main>
  );
}

/** Câu báo khi không mở được cuộc trò chuyện, theo `type` (docs/contract/messages.md mục 2). */
function loadError(e: unknown): string {
  if (e instanceof ApiProblem) {
    if (e.slug === 'unauthenticated') return 'Phiên đăng nhập đã hết. Đăng nhập lại để nhắn tin.';
    if (e.slug === 'recipient-not-found' || e.slug === 'validation') {
      return 'Không nhắn được cho người này.';
    }
  }
  return 'Chưa tải được cuộc trò chuyện. Thử tải lại trang sau ít phút.';
}

export default async function ThreadPage({ params }: { params: Promise<{ userId: string }> }) {
  if (!isSupabaseConfigured) {
    return <Unavailable text="Chưa cấu hình Supabase (thiếu biến NEXT_PUBLIC_SUPABASE_*)." />;
  }
  const { userId: raw } = await params;
  const userId = DirectUserId.safeParse(raw);
  if (!userId.success) return <Unavailable text="Không nhắn được cho người này." />;

  const [me, loaded, trips] = await Promise.all([
    currentUser(),
    fetchThread(userId.data).then(
      (thread) => ({ ok: true as const, thread }),
      (error: unknown) => ({ ok: false as const, error }),
    ),
    // Không đọc được nhóm thì vẫn nhắn được; hộp mời báo lỗi riêng.
    listTrips().catch(() => null),
  ]);
  if (!me) return <Unavailable text="Phiên đăng nhập đã hết. Đăng nhập lại để nhắn tin." />;
  if (!loaded.ok) return <Unavailable text={loadError(loaded.error)} />;

  const { user, messages, hasMore } = loaded.thread;
  return (
    <main className={`${styles.main} ${messageStyles.threadMain}`}>
      <BackLink />
      <Thread
        key={user.userId}
        meId={me.id}
        peer={{
          userId: user.userId,
          name: user.displayName,
          initial: user.displayName.trim().charAt(0).toUpperCase() || '?',
          avatarSrc: avatarUrl(SUPABASE_URL, user.avatarPath),
        }}
        initialMessages={messages}
        initialHasMore={hasMore}
        trips={trips ? trips.trips.map((t) => tripOption(t, user.userId)) : null}
      />
    </main>
  );
}
