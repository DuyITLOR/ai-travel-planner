import { PinGlyph } from '../../PinGlyph';
import styles from './chat.module.css';

/** Avatar 28 px đầu mỗi lượt của Agent; trang trí, tên người nói đã có trong chữ cho trình đọc. */
export function AgentAvatar() {
  return (
    <span className={styles.avatar} aria-hidden="true">
      <PinGlyph size={16} />
    </span>
  );
}
