import type { Metadata } from 'next';
import { UsersIcon } from '@/components/icons/UsersIcon';
import { joinTripAction } from '../../actions';
import styles from '../../trips.module.css';
import { JoinForm } from './JoinForm';

export const metadata: Metadata = { title: 'Lời mời vào nhóm · AI Travel Planner' };

/**
 * Link mời `/trips/join/<token>`. Mở link không tự vào nhóm (trình duyệt hay app chat có thể tải
 * trước link): người được mời bấm nút, và api kiểm tra token, hạn 7 ngày và số người.
 */
export default async function JoinTripPage({ params }: { params: Promise<{ token: string }> }) {
  const { token } = await params;
  return (
    <main className={styles.page}>
      <div className={styles.wrap}>
        <section className={`${styles.card} ${styles.joinCard}`} aria-labelledby="join-title">
          <span className={styles.emptyIcon}>
            <UsersIcon size={28} />
          </span>
          <span className={styles.eyebrow}>Lời mời</span>
          <h1 id="join-title" className={styles.title}>
            Bạn được mời vào một nhóm đi chơi
          </h1>
          <p className={styles.lead}>
            Vào nhóm để xem tổng ngân sách, đặt mức chi tối đa của riêng bạn và cùng lên lịch trình.
            Các thành viên sẽ thấy tên hiển thị và mức chi bạn đặt.
          </p>
          <JoinForm action={joinTripAction.bind(null, decodeURIComponent(token))} />
        </section>
      </div>
    </main>
  );
}
