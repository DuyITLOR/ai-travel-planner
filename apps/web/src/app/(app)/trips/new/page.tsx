import type { Metadata } from 'next';
import { conversationParam } from '@/lib/agent/history';
import appStyles from '../../app.module.css';
import { AgentChat } from './AgentChat';
import styles from './chat.module.css';

export const metadata: Metadata = { title: 'Chat với Agent · Lịch trình · AI Travel Planner' };

type SearchParams = Promise<Record<string, string | string[] | undefined>>;

// Cần đăng nhập: `/trips` nằm trong PROTECTED_PREFIXES, middleware chuyển về trang đăng nhập.
// Trang chat cao bằng màn hình (`.fill`): chỉ khung tin nhắn cuộn, header và ô chat đứng yên.
// `?c=<id>` là cuộc đã lưu cần mở; đọc ở server để không cần `useSearchParams` trong chat.
export default async function NewTripPage({ searchParams }: { searchParams: SearchParams }) {
  const { c } = await searchParams;
  return (
    <main className={`${appStyles.fill} ${styles.withHistory}`} data-chat-history>
      <h1 className={appStyles.sr}>Lập lịch một ngày</h1>
      <AgentChat initialConversationId={conversationParam(c)} />
    </main>
  );
}
