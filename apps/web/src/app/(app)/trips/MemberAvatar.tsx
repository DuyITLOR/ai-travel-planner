import styles from './trips.module.css';

const TONES = [styles.tone0, styles.tone1, styles.tone2, styles.tone3, styles.tone4, styles.tone5];

/** Cùng một người luôn cùng một màu: chọn theo `userId`, không theo vị trí trong danh sách. */
function toneOf(seed: string): string | undefined {
  let h = 0;
  for (const c of seed) h = (h * 31 + (c.codePointAt(0) ?? 0)) % 9973;
  return TONES[h % TONES.length];
}

/** Chữ cái đầu của tên trên nền màu; api nhóm không trả ảnh đại diện. Trang trí: tên ở cạnh. */
export function MemberAvatar({
  name,
  seed,
  size = 'medium',
}: {
  name: string;
  seed: string;
  size?: 'small' | 'medium';
}) {
  const initial = (name.trim() || '?').charAt(0).toUpperCase();
  const sizeClass = size === 'small' ? styles.avatarSmall : '';
  return (
    <span className={`${styles.avatar} ${sizeClass} ${toneOf(seed) ?? ''}`} aria-hidden="true">
      {initial}
    </span>
  );
}
