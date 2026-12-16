import { avatarUrl } from '@/lib/posts/image';
import { SUPABASE_URL } from '@/lib/supabase/config';
import styles from './trips.module.css';

const TONES = [styles.tone0, styles.tone1, styles.tone2, styles.tone3, styles.tone4, styles.tone5];

/** Cùng một người luôn cùng một màu: chọn theo `userId`, không theo vị trí trong danh sách. */
function toneOf(seed: string): string | undefined {
  let h = 0;
  for (const c of seed) h = (h * 31 + (c.codePointAt(0) ?? 0)) % 9973;
  return TONES[h % TONES.length];
}

/**
 * Ảnh đại diện của thành viên; chưa có ảnh thì chữ cái đầu của tên trên nền màu. Trang trí:
 * tên luôn ghi bằng chữ ở cạnh, nên ảnh có `alt` rỗng.
 */
export function MemberAvatar({
  name,
  seed,
  avatarPath,
  size = 'medium',
}: {
  name: string;
  seed: string;
  avatarPath: string | null;
  size?: 'small' | 'medium';
}) {
  const sizeClass = size === 'small' ? styles.avatarSmall : '';
  const src = avatarUrl(SUPABASE_URL, avatarPath);
  if (src) {
    // URL công khai của Supabase Storage, ảnh đã thu về 256 px khi tải lên: <img> thường,
    // như avatar ở Cộng đồng và header.
    return (
      <img
        src={src}
        alt=""
        loading="lazy"
        className={`${styles.avatar} ${styles.avatarImg} ${sizeClass}`}
      />
    );
  }
  const initial = (name.trim() || '?').charAt(0).toUpperCase();
  return (
    <span className={`${styles.avatar} ${sizeClass} ${toneOf(seed) ?? ''}`} aria-hidden="true">
      {initial}
    </span>
  );
}
