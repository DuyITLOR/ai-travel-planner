import type { TripMember } from '@atp/shared';
import { MemberAvatar } from './MemberAvatar';
import styles from './trips.module.css';

/** Vài avatar chồng lên nhau, phần còn lại thành "+n". Trang trí: số người ghi bằng chữ ở cạnh. */
export function AvatarStack({ members, max = 4 }: { members: TripMember[]; max?: number }) {
  const shown = members.slice(0, max);
  const rest = members.length - shown.length;
  return (
    <span className={styles.stack} aria-hidden="true">
      {shown.map((m) => (
        <MemberAvatar
          key={m.userId}
          name={m.displayName}
          seed={m.userId}
          avatarPath={m.avatarPath ?? null}
          size="small"
        />
      ))}
      {rest > 0 ? <span className={`${styles.avatar} ${styles.avatarSmall}`}>+{rest}</span> : null}
    </span>
  );
}
