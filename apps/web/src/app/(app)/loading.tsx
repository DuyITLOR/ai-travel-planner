import styles from './loading.module.css';

// Hiện ngay khi chuyển trang, trong lúc server lấy dữ liệu. Header ở layout vẫn giữ nguyên.
export default function Loading() {
  return (
    <div className={styles.wrap} role="status" aria-live="polite">
      <span className={styles.spinner} aria-hidden="true" />
      <span className={styles.text}>Đang tải…</span>
    </div>
  );
}
