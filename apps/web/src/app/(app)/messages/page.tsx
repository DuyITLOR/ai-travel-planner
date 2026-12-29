import type { Metadata } from 'next';
import { ChatIcon } from '@/components/icons/ChatIcon';
import styles from './messages.module.css';

export const metadata: Metadata = { title: 'Tin nhắn · AI Travel Planner' };

/** Chưa mở cuộc nào: màn rộng hiện lời nhắc ở cột phải, màn hẹp chỉ có danh sách (layout). */
export default function MessagesPage() {
  return (
    <div className={styles.placeholder}>
      <ChatIcon size={32} />
      <p>Chọn một cuộc trò chuyện để bắt đầu nhắn tin.</p>
    </div>
  );
}
