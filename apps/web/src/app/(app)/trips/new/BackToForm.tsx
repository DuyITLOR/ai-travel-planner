import Link from 'next/link';
import { ITINERARY_PATH } from '@/lib/auth/routes';
import styles from './chat.module.css';

/** Lối về form của Lịch trình (nhập ngày, giờ, ngân sách hoặc tự xếp tay) từ trang chat. */
export function BackToForm() {
  return (
    <Link href={ITINERARY_PATH} className={styles.backToForm}>
      <svg
        aria-hidden="true"
        width="18"
        height="18"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <path d="M19 12H5M12 19l-7-7 7-7" />
      </svg>
      Quay lại nhập form
    </Link>
  );
}
