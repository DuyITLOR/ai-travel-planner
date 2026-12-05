import type { Metadata } from 'next';
import appStyles from '../../app.module.css';
import { AgentChat } from './AgentChat';

export const metadata: Metadata = { title: 'Lập lịch · AI Travel Planner' };

// Cần đăng nhập: `/trips` nằm trong PROTECTED_PREFIXES, middleware chuyển về trang đăng nhập.
// Trang chat cao bằng màn hình (`.fill`): chỉ khung tin nhắn cuộn, header và ô chat đứng yên.
export default function NewTripPage() {
  return (
    <main className={appStyles.fill}>
      <h1 className={appStyles.sr}>Lập lịch một ngày</h1>
      <AgentChat />
    </main>
  );
}
