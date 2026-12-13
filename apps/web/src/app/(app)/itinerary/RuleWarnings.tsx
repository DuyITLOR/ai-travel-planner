import type { RuleWarning } from '@atp/shared';
import styles from './itinerary.module.css';

/**
 * Cảnh báo không chặn lưu của bộ luật (RuleWarning, docs/contract/agent.md mục 3), ví dụ
 * `rain-unchecked`: ngày chưa có dự báo nên chưa kiểm tra mưa ở một điểm ngoài trời. Ghi chú màu
 * vàng, không phải cảnh báo đỏ: lịch vẫn lưu được. Hiện nguyên `message` nên mã lạ cũng hiện được.
 */
export function RuleWarnings({
  warnings,
  label,
}: {
  warnings: readonly (RuleWarning & { day?: string | undefined })[];
  /** Tiền tố của từng dòng, ví dụ "Ngày 2: " ở chuyến nhiều ngày. */
  label?: (warning: RuleWarning & { day?: string | undefined }) => string;
}) {
  if (warnings.length === 0) return null;
  return (
    <div className={styles.ruleWarnings}>
      <strong>Lưu ý: có điểm chưa kiểm tra được</strong>
      <ul>
        {warnings.map((w, i) => (
          <li key={`${w.rule}-${w.day ?? ''}-${w.placeId ?? ''}-${i}`}>
            {label?.(w)}
            {w.message}
          </li>
        ))}
      </ul>
    </div>
  );
}
