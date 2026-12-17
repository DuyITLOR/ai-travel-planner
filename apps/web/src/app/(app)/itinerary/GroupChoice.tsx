'use client';

import type { GroupOption } from '@/lib/trips/groups';
import styles from './itinerary.module.css';
import { vnd } from './ScheduleTimeline';

/**
 * "Lập cho": tự nhập số người và tiền, hay một nhóm đã có. Chọn nhóm thì form không hỏi số người
 * hay tiền nữa (lấy từ nhóm) và lịch được lưu vào nhóm đó. Không có nhóm nào thì không hiện gì.
 */
export function GroupChoice({
  groups,
  value,
  onChange,
  name,
}: {
  groups: GroupOption[];
  value: string | null;
  onChange: (tripId: string | null) => void;
  /** Tên chung của các ô radio, khác nhau giữa các form trên cùng trang. */
  name: string;
}) {
  if (groups.length === 0) return null;
  return (
    <fieldset className={styles.fieldset}>
      <legend className={styles.label}>Lập cho</legend>
      <div className={styles.groupChoice}>
        <label className={styles.groupOption}>
          <input
            type="radio"
            name={name}
            checked={value === null}
            onChange={() => onChange(null)}
          />
          <span className={styles.groupOptionText}>
            <strong>Tự nhập</strong>
            <span>Bạn đặt số người và tiền</span>
          </span>
        </label>
        {groups.map((g) => (
          <label key={g.id} className={styles.groupOption}>
            <input
              type="radio"
              name={name}
              checked={value === g.id}
              onChange={() => onChange(g.id)}
            />
            <span className={styles.groupOptionText}>
              <strong>{g.name}</strong>
              <span>
                {g.memberCount} người · {vnd(g.budgetVnd)}
              </span>
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}
