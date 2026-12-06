import styles from './travel.module.css';

/** Ảnh đại diện; chưa có ảnh thì hiện chữ cái đầu của tên. */
export function Avatar({
  src,
  name,
  size = 'medium',
}: {
  src: string | null;
  name: string;
  size?: 'medium' | 'large';
}) {
  const className = size === 'large' ? `${styles.avatar} ${styles.avatarLarge}` : styles.avatar;
  if (src) {
    // data URL do trình duyệt tạo: next/image không tối ưu được nên dùng <img> thường.
    return <img src={src} alt="Ảnh đại diện" className={className} />;
  }
  return (
    <span className={className} aria-hidden="true">
      {(name.trim() || '?').charAt(0).toUpperCase()}
    </span>
  );
}
