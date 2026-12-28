import styles from '../../loading.module.css';
import messageStyles from '../messages.module.css';

/** Chỉ khung chat chờ tải; danh sách bên trái giữ nguyên. */
export default function ThreadLoading() {
  return (
    <div className={messageStyles.thread} data-thread>
      <div className={styles.wrap} role="status" aria-live="polite">
        <span className={styles.spinner} aria-hidden="true" />
        <span className={styles.text}>Đang tải…</span>
      </div>
    </div>
  );
}
