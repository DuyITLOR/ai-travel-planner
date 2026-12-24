import { READ_ONLY_NOTE } from '@/lib/admin/access';
import styles from './admin.module.css';

/** Thay cho nút thao tác khi người xem là observer (docs/contract/admin.md mục 5: chỉ admin ghi). */
export function ReadOnlyNote() {
  return <p className={styles.readOnly}>{READ_ONLY_NOTE}</p>;
}
