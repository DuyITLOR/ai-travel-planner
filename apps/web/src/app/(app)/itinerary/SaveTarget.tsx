import Link from 'next/link';
import { TRIPS_PATH } from '@/lib/auth/routes';
import type { GroupOption } from '@/lib/trips/groups';
import styles from './itinerary.module.css';

/**
 * Lịch sẽ được lưu vào đâu (docs/contract/itineraries.md 3.2 "Lưu vào nhóm"). Nhóm được chọn ở ô
 * "Lập cho" đầu form; ở đây chỉ nhắc lại cạnh nút Lưu.
 */
export function SaveTarget({ groups, value }: { groups: GroupOption[]; value: string | null }) {
  const chosen = groups.find((g) => g.id === value);
  if (chosen) {
    return (
      <p className={styles.footNote}>
        Lưu vào nhóm <strong>“{chosen.name}”</strong>. Server kiểm tra lại với tiền của nhóm; thành
        viên thấy lịch sau khi lưu.
      </p>
    );
  }
  if (groups.length === 0) {
    return (
      <p className={styles.footNote}>
        Đi cùng bạn bè? <Link href={TRIPS_PATH}>Tạo nhóm</Link> để lưu lịch cho cả nhóm.
      </p>
    );
  }
  return <p className={styles.footNote}>Lịch riêng: chỉ bạn xem được.</p>;
}
