import type { Metadata } from 'next';
import appStyles from '../../app.module.css';
import { AgentChat } from './AgentChat';
import styles from './chat.module.css';

export const metadata: Metadata = { title: 'Lập lịch · AI Travel Planner' };

// Cần đăng nhập: `/trips` nằm trong PROTECTED_PREFIXES, middleware chuyển về trang đăng nhập.
export default function NewTripPage() {
  return (
    <main className={`${appStyles.main} ${styles.page}`}>
      <header className={styles.intro}>
        <h1 className={appStyles.title}>Lập lịch một ngày</h1>
        <p className={appStyles.muted}>
          Kể cho Agent ngày đi, khung giờ, số người, mức chi mỗi người và bạn thích gì. Agent đề
          xuất điểm đến, bạn bỏ hoặc ghim, rồi Agent xếp lịch kèm món và chi phí.
        </p>
      </header>
      <AgentChat />
    </main>
  );
}
