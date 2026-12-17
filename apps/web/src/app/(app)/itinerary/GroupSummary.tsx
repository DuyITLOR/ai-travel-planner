import { UsersIcon } from '@/components/icons/UsersIcon';
import type { GroupOption } from '@/lib/trips/groups';
import styles from './itinerary.module.css';
import { vnd } from './ScheduleTimeline';

/** Số người và tiền của nhóm đang chọn, thay cho các ô nhập. */
export function GroupSummary({ group, multi }: { group: GroupOption; multi: boolean }) {
  return (
    <div className={styles.groupSummary}>
      <span className={styles.groupSummaryIcon}>
        <UsersIcon size={18} />
      </span>
      <dl>
        <div>
          <dt>Số người</dt>
          <dd>{group.memberCount}</dd>
        </div>
        <div>
          <dt>Tổng ngân sách{multi ? ' (cả chuyến)' : ''}</dt>
          <dd>{vnd(group.budgetVnd)}</dd>
        </div>
        <div>
          <dt>Mức chi thấp nhất</dt>
          <dd>{group.lowestCapVnd === null ? 'Chưa ai đặt' : vnd(group.lowestCapVnd)}</dd>
        </div>
      </dl>
    </div>
  );
}
