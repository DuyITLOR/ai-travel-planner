'use client';

import Link from 'next/link';
import { useId } from 'react';
import { TRIPS_PATH } from '@/lib/auth/routes';
import type { GroupOption } from '@/lib/trips/groups';
import styles from './itinerary.module.css';
import { vnd } from './ScheduleTimeline';

/**
 * "Lưu vào": riêng mình, hay một nhóm (docs/contract/itineraries.md 3.2 "Lưu vào nhóm"). Lịch
 * chỉ tới nhóm qua nút Lưu, sau khi server kiểm tra lại với mức tiền của nhóm.
 */
export function SaveTarget({
  groups,
  value,
  onChange,
  disabled,
}: {
  groups: GroupOption[];
  value: string | null;
  onChange: (tripId: string | null) => void;
  disabled?: boolean;
}) {
  const id = useId();
  const chosen = groups.find((g) => g.id === value);

  if (groups.length === 0) {
    return (
      <p className={styles.footNote}>
        Đi cùng bạn bè? <Link href={TRIPS_PATH}>Tạo nhóm</Link> để lưu lịch cho cả nhóm.
      </p>
    );
  }

  return (
    <div className={styles.field}>
      <label htmlFor={id} className={styles.label}>
        Lưu vào
      </label>
      <select
        id={id}
        className={styles.input}
        value={value ?? ''}
        disabled={disabled}
        aria-describedby={`${id}-help`}
        onChange={(e) => onChange(e.target.value === '' ? null : e.target.value)}
      >
        <option value="">Chỉ mình tôi</option>
        {groups.map((g) => (
          <option key={g.id} value={g.id}>
            Nhóm “{g.name}” · {g.memberCount} người
          </option>
        ))}
      </select>
      <p id={`${id}-help`} className={styles.help}>
        {chosen
          ? `Server kiểm tra lại với ${chosen.memberCount} người, tổng ${vnd(chosen.budgetVnd)}` +
            (chosen.lowestCapVnd === null
              ? ''
              : ` và cap thấp nhất ${vnd(chosen.lowestCapVnd)} mỗi người`) +
            '. Thành viên chỉ thấy lịch sau khi lưu.'
          : 'Chỉ bạn xem được lịch này.'}
      </p>
    </div>
  );
}
